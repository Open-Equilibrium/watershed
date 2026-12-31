use serde_json::{Value, json};

use crate::t3::answer::answers;

const CUT: &str = "\n\n[truncated]";

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    Added,
    Deleted,
    Renamed,
    Modified,
}

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct DiffFile of "review.getDiffPreview.sources.[].files.[]" {
        pub path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub previous_path: Option<String> = "previousPath",
        pub change: FileChange = "changeType" => FileChange::of,
        pub added: u32 = "additions",
        pub removed: u32 = "deletions",
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiffSource {
    WorkingTree,
    Branch {
        base: Option<String>,
        merge_base: Option<String>,
    },
    Commit(String),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffFiles {
    pub files: Vec<DiffFile>,
    pub merge_base: Option<String>,
    pub incomplete: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct FilePatch {
    pub text: String,
    pub cut: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DiffSection {
    pub repository_path: Option<String>,
    pub name: String,
    pub folder: String,
    pub files: Vec<DiffFile>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnDiff {
    pub sections: Vec<DiffSection>,
    pub incomplete: bool,
}

impl FileChange {
    pub(crate) fn of(kind: &Value) -> Self {
        match kind.as_str() {
            Some("new" | "added") => Self::Added,
            Some("deleted" | "removed") => Self::Deleted,
            Some("rename-pure" | "rename-changed" | "renamed") => Self::Renamed,
            _ => Self::Modified,
        }
    }

    fn asked(self) -> &'static str {
        match self {
            Self::Added => "new",
            Self::Deleted => "deleted",
            Self::Renamed => "rename-changed",
            Self::Modified => "change",
        }
    }
}

impl DiffFile {
    pub(crate) fn asked(&self, source: &str) -> Value {
        json!({
            "path": self.path,
            "previousPath": self.previous_path,
            "sourceKind": source,
            "changeType": self.change.asked(),
        })
    }
}

const NOT_UTF8: &str = "The name of this file is not valid UTF-8, so its changes cannot be shown.";

pub(crate) fn readable(path: &str) -> Result<(), String> {
    if path.contains(char::REPLACEMENT_CHARACTER) {
        return Err(NOT_UTF8.to_owned());
    }
    Ok(())
}

impl FilePatch {
    pub(crate) fn of(text: &str, cut: bool) -> Self {
        let kept = before_cut(text);
        Self {
            text: kept.unwrap_or(text).to_owned(),
            cut: cut || kept.is_some(),
        }
    }
}

fn before_cut(diff: &str) -> Option<&str> {
    diff.strip_suffix(CUT)
}

pub(crate) fn is_cut(diff: &str) -> bool {
    before_cut(diff).is_some()
}

pub(crate) fn known_files(diff: &str) -> Vec<(DiffFile, FilePatch)> {
    let kept = before_cut(diff);
    let mut files: Vec<_> = split(kept.unwrap_or(diff))
        .into_iter()
        .map(|(file, text)| (file, FilePatch { text, cut: false }))
        .collect();
    if kept.is_some()
        && files
            .pop_if(|(_, last)| !last.text.contains('\n'))
            .is_none()
        && let Some((_, last)) = files.last_mut()
    {
        last.cut = true;
    }
    files
}

pub(crate) fn split(diff: &str) -> Vec<(DiffFile, String)> {
    let starts: Vec<usize> = diff
        .match_indices("diff --git ")
        .map(|(at, _)| at)
        .filter(|&at| at == 0 || diff.as_bytes()[at - 1] == b'\n')
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(index, &start)| {
            let end = starts.get(index + 1).copied().unwrap_or(diff.len());
            let patch = &diff[start..end];
            let section = &patch["diff --git ".len()..];
            let (head, lines) = section
                .find("\n@@")
                .map_or((section, ""), |at| section.split_at(at + 1));
            let previous_path = head
                .lines()
                .find_map(|line| line.strip_prefix("rename from "))
                .map(plain);
            let copied = head.contains("\ncopy from ");
            let change = if copied || head.contains("\nnew file mode") {
                FileChange::Added
            } else if head.contains("\ndeleted file mode") {
                FileChange::Deleted
            } else if previous_path.is_some() {
                FileChange::Renamed
            } else {
                FileChange::Modified
            };
            let count = |sign| {
                let counted = lines.lines().filter(|line| line.starts_with(sign)).count();
                u32::try_from(counted).unwrap_or(u32::MAX)
            };
            let file = DiffFile {
                path: path_of(head),
                previous_path,
                change,
                added: count('+'),
                removed: count('-'),
            };
            (file, patch.to_owned())
        })
        .collect()
}

fn path_of(head: &str) -> String {
    let moved = head.lines().find_map(|line| {
        line.strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
    });
    if let Some(to) = moved {
        return plain(to);
    }
    let header = head.lines().next().unwrap_or_default();
    let (old, new) = match unquote(header) {
        Some((old, rest)) => (old, plain(rest.trim_start())),
        None => match header.split_once(" \"") {
            Some((old, _)) => (old.to_owned(), plain(&header[old.len() + 1..])),
            None => halves(header),
        },
    };
    let prefixed = |path: &str| path.as_bytes().get(1) == Some(&b'/');
    if old != new && prefixed(&old) && prefixed(&new) {
        new[2..].to_owned()
    } else {
        new
    }
}

fn halves(header: &str) -> (String, String) {
    let middle = header.len() / 2;
    let named_twice =
        |a: &str, b: &str| a == b || (a.get(1..) == b.get(1..) && a.get(1..2) == Some("/"));
    match (header.get(..middle), header.get(middle..)) {
        (Some(old), Some(rest)) => rest
            .strip_prefix(' ')
            .filter(|new| named_twice(old, new))
            .map(|new| (old.to_owned(), new.to_owned())),
        _ => None,
    }
    .or_else(|| {
        let at = header.rfind(" b/")?;
        Some((header[..at].to_owned(), header[at + 1..].to_owned()))
    })
    .unwrap_or_default()
}

fn plain(name: &str) -> String {
    unquote(name).map_or_else(|| name.to_owned(), |(path, _)| path)
}

fn unquote(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?.as_bytes();
    let mut decoded = Vec::with_capacity(body.len());
    let mut index = 0;
    while let Some(&byte) = body.get(index) {
        index += 1;
        match byte {
            b'"' => {
                let rest = &text[index + 1..];
                return Some((String::from_utf8_lossy(&decoded).into_owned(), rest));
            }
            b'\\' => {
                let escaped = *body.get(index)?;
                index += 1;
                decoded.push(match escaped {
                    b'a' => 0x07,
                    b'b' => 0x08,
                    b'f' => 0x0c,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'v' => 0x0b,
                    b'"' | b'\\' => escaped,
                    b'0'..=b'3' => {
                        let digits = body.get(index - 1..index + 2)?;
                        index += 2;
                        u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok()?
                    }
                    _ => return None,
                });
            }
            _ => decoded.push(byte),
        }
    }
    None
}
