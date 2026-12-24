use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use flate2::bufread::GzDecoder;

use super::windows_device;

const BLOCK: usize = 512;
const INFO_FILE: &str = "bundle-info";
const MOST_FILLING: u64 = 64 * 1024;

pub(crate) struct Contents {
    pub root: String,
    pub info: String,
    pub size: u64,
    pub most_entries: usize,
}

pub(crate) fn unpack(
    archive: impl Read,
    folder: &Path,
    contents: &Contents,
) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("Could not create {}: {e}", folder.display());
    fs::create_dir(folder).map_err(failed)?;
    let unpacked = folder.canonicalize().map_err(failed).and_then(|place| {
        crate::platform::owner_only(&place, true)?;
        let reader = Reader {
            tar: GzDecoder::new(BufReader::new(archive)),
            place: &place,
            contents,
            left: contents.size,
            folders: HashSet::new(),
            names: HashSet::new(),
            has_info: false,
        };
        reader
            .unpack()
            .map_err(|what| format!("The archive cannot be unpacked: {what}."))?;
        Ok(place.join(&contents.root))
    });
    unpacked.map_err(|why| match fs::remove_dir_all(folder) {
        Ok(()) => why,
        Err(e) => format!("{why} {} could not be removed: {e}", folder.display()),
    })
}

struct Reader<'a, R> {
    tar: GzDecoder<BufReader<R>>,
    place: &'a Path,
    contents: &'a Contents,
    left: u64,
    folders: HashSet<String>,
    names: HashSet<String>,
    has_info: bool,
}

struct Entry {
    path: String,
    is_folder: bool,
    runs: bool,
    size: u64,
}

impl<R: Read> Reader<'_, R> {
    fn unpack(mut self) -> Result<(), String> {
        loop {
            let block = self.block()?;
            if is_zero(&block) {
                break;
            }
            let entry = Entry::read(&block)?;
            self.admit(&entry)
                .map_err(|why| format!("{:?} {why}", entry.path))?;
            if entry.is_folder {
                fs::create_dir(self.place.join(&entry.path))
                    .map_err(|e| could_not_write(&entry, &e))?;
                self.folders.insert(entry.path);
            } else {
                self.write(&entry)?;
                self.has_info |= entry.path == format!("{}/{INFO_FILE}", self.contents.root);
            }
        }
        self.end()?;
        if self.left > 0 {
            return Err("it holds less than was signed".to_owned());
        }
        self.check_info()
    }

    fn block(&mut self) -> Result<[u8; BLOCK], String> {
        let mut block = [0; BLOCK];
        self.tar
            .read_exact(&mut block)
            .map_err(|e| unreadable(&e))?;
        Ok(block)
    }

    fn admit(&mut self, entry: &Entry) -> Result<(), String> {
        if !entry.path.split('/').all(portable) {
            return Err("has a name that is not allowed".to_owned());
        }
        let root = &self.contents.root;
        let is_root = entry.path == *root;
        let parent = entry.path.rsplit_once('/').map(|(parent, _)| parent);
        if !is_root && entry.path.split('/').next() != Some(root) {
            return Err(format!("lies outside {root}"));
        }
        if !parent.map_or(entry.is_folder, |parent| self.folders.contains(parent)) {
            return Err("does not lie in a folder that came before it".to_owned());
        }
        if !self.names.insert(entry.path.to_ascii_lowercase()) {
            return Err("is there twice, or differs from another only in case".to_owned());
        }
        let most = self.contents.most_entries;
        if self.names.len() > most {
            return Err(format!("is one more than {most} entries"));
        }
        self.left = self
            .left
            .checked_sub(entry.size)
            .ok_or("holds more than was signed")?;
        Ok(())
    }

    fn write(&mut self, entry: &Entry) -> Result<(), String> {
        let mut file = create(&self.place.join(&entry.path), entry.runs)
            .map_err(|e| could_not_write(entry, &e))?;
        let mut left = entry.size;
        let mut part = vec![0; 64 * 1024];
        while left > 0 {
            let length = usize::try_from(left).map_or(part.len(), |left| left.min(part.len()));
            let part = &mut part[..length];
            self.tar.read_exact(part).map_err(|e| unreadable(&e))?;
            file.write_all(part)
                .map_err(|e| could_not_write(entry, &e))?;
            left -= length as u64;
        }
        let filling = entry.size.next_multiple_of(BLOCK as u64) - entry.size;
        self.zeros(filling).map(|_| ())
    }

    fn zeros(&mut self, most: u64) -> Result<u64, String> {
        let mut filling = Vec::new();
        (&mut self.tar)
            .take(most)
            .read_to_end(&mut filling)
            .map_err(|e| unreadable(&e))?;
        if !is_zero(&filling) {
            return Err("it holds something between or after its files".to_owned());
        }
        Ok(filling.len() as u64)
    }

    fn end(&mut self) -> Result<(), String> {
        let filled = self.zeros(MOST_FILLING + 1)?;
        if filled < BLOCK as u64 {
            return Err("it ends too early".to_owned());
        }
        let rest = self.tar.get_mut().fill_buf().map_err(|e| unreadable(&e))?;
        if filled > MOST_FILLING || !rest.is_empty() {
            return Err("it goes on after its end".to_owned());
        }
        Ok(())
    }

    fn check_info(&self) -> Result<(), String> {
        let info = self.place.join(&self.contents.root).join(INFO_FILE);
        let mut told = Vec::new();
        let most = self.contents.info.len() as u64 + 1;
        let read = File::open(info).and_then(|info| info.take(most).read_to_end(&mut told));
        if !self.has_info || read.is_err() || told != self.contents.info.as_bytes() {
            return Err("its bundle-info does not name this version and platform".to_owned());
        }
        Ok(())
    }
}

impl Entry {
    fn read(block: &[u8; BLOCK]) -> Result<Self, String> {
        let damaged = || "it has a damaged entry".to_owned();
        let sum = block.iter().enumerate().map(|(at, byte)| match at {
            148..156 => u64::from(b' '),
            _ => u64::from(*byte),
        });
        let is_ustar = block[257..265] == *b"ustar\x0000";
        if !is_ustar || octal(&block[148..156]) != Some(sum.sum()) {
            return Err(damaged());
        }
        let name = text(&block[..100]).ok_or_else(damaged)?;
        let path = match text(&block[345..500]).ok_or_else(damaged)? {
            "" => name.to_owned(),
            folder => format!("{folder}/{name}"),
        };
        let kind = match block[156] {
            b'0' | b'5' => None,
            b'1' | b'2' => Some("is a link"),
            b'3' | b'4' => Some("is a device"),
            b'6' => Some("is a pipe"),
            _ => Some("is neither a file nor a folder"),
        };
        if let Some(kind) = kind {
            return Err(format!("{path:?} {kind}"));
        }
        let is_folder = block[156] == b'5';
        let size = octal(&block[124..136]).ok_or_else(damaged)?;
        let mode = octal(&block[100..108]).ok_or_else(damaged)?;
        if text(&block[157..257]) != Some("") || (is_folder && size > 0) {
            return Err(damaged());
        }
        if mode > 0o777 {
            return Err(format!("{path:?} has special rights"));
        }
        let path = match path.strip_suffix('/') {
            Some(folder) if is_folder => folder.to_owned(),
            _ => path,
        };
        Ok(Self {
            path,
            is_folder,
            runs: mode & 0o111 != 0,
            size,
        })
    }
}

fn text(field: &[u8]) -> Option<&str> {
    let end = field.iter().position(|byte| *byte == 0);
    let (text, rest) = field.split_at(end.unwrap_or(field.len()));
    is_zero(rest).then(|| str::from_utf8(text).ok()).flatten()
}

fn octal(field: &[u8]) -> Option<u64> {
    let end = field.iter().position(|byte| [0, b' '].contains(byte))?;
    let (digits, rest) = field.split_at(end);
    let plain = digits.iter().all(|byte| (b'0'..=b'7').contains(byte))
        && rest.iter().all(|byte| [0, b' '].contains(byte));
    let digits = str::from_utf8(digits).ok().filter(|_| plain)?;
    u64::from_str_radix(digits, 8).ok()
}

fn is_zero(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0)
}

fn portable(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !windows_device(name)
        && name
            .bytes()
            .all(|byte| (b' '..=b'~').contains(&byte) && !br#"\:*?"<>|"#.contains(&byte))
}

fn create(path: &Path, runs: bool) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if runs { 0o755 } else { 0o644 });
    #[cfg(not(unix))]
    let _ = runs;
    options.open(path)
}

fn unreadable(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::UnexpectedEof => "it ends too early".to_owned(),
        _ => format!("it could not be read: {error}"),
    }
}

fn could_not_write(entry: &Entry, error: &std::io::Error) -> String {
    format!("{:?} could not be written: {error}", entry.path)
}
