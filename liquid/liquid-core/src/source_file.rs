use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::csv_file::{Records, decode};
use crate::source_listing::Rules;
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
pub struct SourceFileEntry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderEntries {
    pub entries: Vec<SourceFileEntry>,
    pub ignored: Vec<SourceFileEntry>,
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

fn table(text: &str, tab: bool) -> Result<SourceTable, Error> {
    #[cfg(test)]
    count(1);
    let first = text.lines().next().unwrap_or_default();
    let header_width = |separator| {
        let header = Records::of(first, separator).next(MAX_FIELDS + 1);
        header.map_or(0, |header| header.len())
    };
    let separator = if tab {
        '\t'
    } else if header_width(';') > header_width(',') {
        ';'
    } else {
        ','
    };
    let comma = separator == ';';
    let mut records = Records::of(text, separator);
    let mut rows = Vec::new();
    while let Some(row) = records.next_filled(MAX_FIELDS + 1) {
        if row.len() > MAX_FIELDS {
            return Err(Error::TooLarge);
        }
        rows.push(row);
    }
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

pub(crate) fn read_capped(path: &Path) -> Result<Vec<u8>, Error> {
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

fn within(root: &Path, inside: &str) -> Result<(PathBuf, Rules), Error> {
    if inside.is_empty() {
        return Ok((root.to_path_buf(), Rules::default().in_folder(root)));
    }
    let relative = Path::new(inside);
    let plain = |component| matches!(component, Component::Normal(_));
    if !relative.components().all(plain) {
        return Err(Error::NotFound);
    }
    let base = root.canonicalize().map_err(missing)?;
    let path = base.join(relative).canonicalize().map_err(missing)?;
    let resolved = path.strip_prefix(&base).map_err(|_| Error::NotFound)?;
    let rules = Rules::along(&base, resolved)?;
    if resolved != relative {
        Rules::along(&base, relative)?;
    }
    Ok((path, rules))
}

pub fn list_source(root: &Path, inside: &str) -> Result<FolderEntries, Error> {
    let (folder, rules) = within(root, inside)?;
    let mut listed = FolderEntries::default();
    for item in std::fs::read_dir(&folder).map_err(missing)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        let Ok(metadata) = item.metadata() else {
            continue;
        };
        let ignored = name != ".git" && rules.leave_out(&item.path(), metadata.is_dir());
        if name.starts_with('.') && !ignored {
            continue;
        }
        let into = if ignored {
            &mut listed.ignored
        } else {
            &mut listed.entries
        };
        into.push(SourceFileEntry {
            folder: metadata.is_dir(),
            size: if metadata.is_dir() { 0 } else { metadata.len() },
            modified: modified(&metadata),
            name,
        });
    }
    for part in [&mut listed.entries, &mut listed.ignored] {
        part.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_lowercase()));
    }
    Ok(listed)
}

pub fn read_source(root: &Path, inside: &str) -> Result<SourceFile, Error> {
    let (path, _) = within(root, inside)?;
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
