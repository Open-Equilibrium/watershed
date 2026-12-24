use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use sha2::{Digest, Sha256};

use crate::{Error, FieldId, MAX_FIELDS};

pub const MAX_SOURCE_FILE: u64 = 50 * 1024 * 1024;
const MAX_SOURCE_CELLS: usize = 1_000_000;

#[cfg(test)]
thread_local! {
    pub(crate) static READS: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

#[cfg(test)]
fn count(what: usize) {
    READS.with(|reads| {
        let mut counts = reads.get();
        counts[what] += 1;
        reads.set(counts);
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub id: FieldId,
    pub name: String,
    pub number: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTable {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    pub comma: bool,
}

impl SourceTable {
    pub(crate) fn fingerprint(&self) -> String {
        #[cfg(test)]
        count(2);
        let mut digest = Sha256::new();
        let mut add = |text: &str| {
            digest.update(text.len().to_le_bytes());
            digest.update(text);
        };
        add(if self.comma { "," } else { "." });
        for column in &self.columns {
            add(column.id.as_str());
            add(if column.number { "number" } else { "text" });
        }
        for cell in self.rows.iter().flatten() {
            add(cell);
        }
        let digest = digest.finalize();
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

const FILE_TICK: Duration = Duration::from_millis(100);
const SECONDS_TICK: Duration = Duration::from_secs(2);

#[derive(PartialEq, Eq)]
pub(crate) struct FileStamp {
    path: PathBuf,
    size: u64,
    turned: [Option<SystemTime>; 2],
    id: [u64; 2],
}

impl FileStamp {
    pub(crate) fn of(path: &Path) -> Result<Self, Error> {
        let metadata = std::fs::metadata(path).map_err(missing)?;
        if !metadata.is_file() {
            return Err(Error::WrongKind);
        }
        #[cfg(unix)]
        let (turned, id) = {
            use std::os::unix::fs::MetadataExt;
            let nanos = u32::try_from(metadata.ctime_nsec()).unwrap_or_default();
            let seconds = u64::try_from(metadata.ctime()).unwrap_or_default();
            let turned = UNIX_EPOCH.checked_add(Duration::new(seconds, nanos));
            (turned, [metadata.dev(), metadata.ino()])
        };
        #[cfg(not(unix))]
        let (turned, id) = (metadata.created().ok(), [0, 0]);
        Ok(Self {
            path: path.to_path_buf(),
            size: metadata.len(),
            turned: [metadata.modified().ok(), turned],
            id,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn is_settled(&self) -> bool {
        self.turned[0].is_some()
            && self.turned.iter().flatten().all(|turned| {
                let since = turned.duration_since(UNIX_EPOCH).unwrap_or_default();
                let tick = match since.subsec_nanos() {
                    0 => SECONDS_TICK,
                    _ => FILE_TICK,
                };
                turned.elapsed().is_ok_and(|quiet| quiet >= tick)
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Table(SourceTable),
    Text(String),
    Image(Vec<u8>),
    Pdf(Vec<u8>),
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub modified: Option<i64>,
    pub shown: Shown,
}

pub(crate) fn column_id(name: &str) -> FieldId {
    let digest = Sha256::digest(name.as_bytes());
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    FieldId::stored(&hex)
}

fn column_ids(names: &[String]) -> Vec<FieldId> {
    let mut taken: HashSet<FieldId> = names.iter().map(|name| column_id(name)).collect();
    let mut seen = HashSet::new();
    let mut copies: HashMap<&str, usize> = HashMap::new();
    names
        .iter()
        .map(|name| {
            if seen.insert(name.as_str()) {
                return column_id(name);
            }
            let copy = copies.entry(name.as_str()).or_insert(2);
            loop {
                let id = column_id(&format!("{name}#{copy}"));
                *copy += 1;
                if taken.insert(id.clone()) {
                    return id;
                }
            }
        })
        .collect()
}

pub(crate) fn number(text: &str, comma: bool) -> Option<f64> {
    let text = text.trim();
    if comma {
        let swapped: String = text
            .chars()
            .map(|char| match char {
                ',' => '.',
                '.' => ',',
                other => other,
            })
            .collect();
        return number(&swapped, false);
    }
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    let grouped = whole.contains(',');
    let fits = all_digits(first)
        && !(grouped && first.len() > 3)
        && groups.all(|group| group.len() == 3 && all_digits(group))
        && all_digits(fraction);
    if !fits {
        return None;
    }
    text.replace(',', "").parse().ok()
}

fn parse_csv(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut explicit = false;
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        match next {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => {
                quoted = true;
                explicit = true;
            }
            '\r' if !quoted => {}
            '\n' if !quoted => {
                if explicit || !row.is_empty() || !cell.is_empty() {
                    row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut row));
                }
                explicit = false;
            }
            separator_char if !quoted && separator_char == separator => {
                row.push(std::mem::take(&mut cell));
            }
            other => cell.push(other),
        }
    }
    if explicit || !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn table(text: &str, tab: bool) -> Result<SourceTable, Error> {
    #[cfg(test)]
    count(1);
    let first = text.lines().next().unwrap_or_default();
    let header_width = |separator| parse_csv(first, separator).first().map_or(0, Vec::len);
    let separator = if tab {
        '\t'
    } else if header_width(';') > header_width(',') {
        ';'
    } else {
        ','
    };
    let comma = separator == ';';
    let mut rows = parse_csv(text, separator);
    let header = if rows.is_empty() {
        Vec::new()
    } else {
        rows.remove(0)
    };
    let width = rows.iter().map(Vec::len).fold(header.len(), usize::max);
    if width > MAX_FIELDS || (rows.len() + 1) * width > MAX_SOURCE_CELLS {
        return Err(Error::TooLarge);
    }
    for row in &mut rows {
        row.resize(width, String::new());
    }
    let names: Vec<String> = (0..width)
        .map(|at| {
            header
                .get(at)
                .filter(|name| !name.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Column {}", at + 1))
        })
        .collect();
    let columns = column_ids(&names)
        .into_iter()
        .zip(names)
        .enumerate()
        .map(|(at, (id, name))| {
            let mut filled = rows
                .iter()
                .map(|row| row[at].trim())
                .filter(|cell| !cell.is_empty());
            let first = filled.next();
            let number = first.is_some_and(|cell| number(cell, comma).is_some())
                && filled.all(|cell| number(cell, comma).is_some());
            Column { id, name, number }
        })
        .collect();
    Ok(SourceTable {
        columns,
        rows,
        comma,
    })
}

fn modified(metadata: &std::fs::Metadata) -> Option<i64> {
    let since = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

fn missing(_: std::io::Error) -> Error {
    Error::NotFound
}

fn read_capped(path: &Path) -> Result<Vec<u8>, Error> {
    #[cfg(test)]
    count(0);
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NONBLOCK.bits() as i32,
    );
    let file = options.open(path).map_err(missing)?;
    let metadata = file.metadata().map_err(missing)?;
    if !metadata.is_file() {
        return Err(Error::WrongKind);
    }
    let mut bytes = Vec::new();
    if metadata.len() <= MAX_SOURCE_FILE {
        file.take(MAX_SOURCE_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(missing)?;
    }
    if metadata.len().max(bytes.len() as u64) > MAX_SOURCE_FILE {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> String {
    let (marked, bom) = Encoding::for_bom(bytes).unwrap_or((UTF_8, 0));
    let body = &bytes[bom..];
    let encoding = if marked == UTF_8 && std::str::from_utf8(body).is_err() {
        WINDOWS_1252
    } else {
        marked
    };
    encoding.decode_without_bom_handling(body).0.into_owned()
}

fn extension(path: &Path) -> String {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.unwrap_or_default().to_ascii_lowercase()
}

pub(crate) fn read_table(path: &Path) -> Result<SourceTable, Error> {
    match extension(path).as_str() {
        kind @ ("csv" | "tsv") => table(&decode(&read_capped(path)?), kind == "tsv"),
        _ => Err(Error::WrongKind),
    }
}

fn shown(path: &Path) -> Result<Shown, Error> {
    let text = || read_capped(path).map(|bytes| decode(&bytes));
    Ok(match extension(path).as_str() {
        "csv" | "tsv" => Shown::Table(read_table(path)?),
        "txt" | "md" | "markdown" => Shown::Text(text()?),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" => Shown::Image(read_capped(path)?),
        "pdf" => Shown::Pdf(read_capped(path)?),
        _ => Shown::Other,
    })
}

fn within(root: &Path, inside: &str) -> Result<PathBuf, Error> {
    if inside.is_empty() {
        return Ok(root.to_path_buf());
    }
    let relative = Path::new(inside);
    let plain = |component| matches!(component, Component::Normal(_));
    if !relative.components().all(plain) {
        return Err(Error::NotFound);
    }
    let base = root.canonicalize().map_err(missing)?;
    let path = base.join(relative).canonicalize().map_err(missing)?;
    if !path.starts_with(&base) {
        return Err(Error::NotFound);
    }
    Ok(path)
}

pub fn list_source(root: &Path, inside: &str) -> Result<Vec<FileEntry>, Error> {
    let folder = within(root, inside)?;
    let mut listed = Vec::new();
    for item in std::fs::read_dir(&folder).map_err(missing)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(metadata) = item.metadata() else {
            continue;
        };
        listed.push(FileEntry {
            folder: metadata.is_dir(),
            size: if metadata.is_dir() { 0 } else { metadata.len() },
            modified: modified(&metadata),
            name,
        });
    }
    listed.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(listed)
}

pub fn read_source(root: &Path, inside: &str) -> Result<SourceFile, Error> {
    let path = within(root, inside)?;
    let metadata = std::fs::metadata(&path).map_err(missing)?;
    if !metadata.is_file() {
        return Err(Error::WrongKind);
    }
    Ok(SourceFile {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        size: metadata.len(),
        modified: modified(&metadata),
        shown: shown(&path)?,
    })
}
