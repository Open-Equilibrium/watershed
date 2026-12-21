use serde_json::Value;

use crate::git::read::{count, list, optional, text};

const DIFF_PAGE_LIMIT: usize = 20;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestFile {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub patch: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestDiff {
    pub files: Vec<PullRequestFile>,
    pub more: bool,
}

impl PullRequestFile {
    fn new(path: String) -> Self {
        Self {
            path,
            added: 0,
            removed: 0,
            patch: String::new(),
        }
    }
}

pub(crate) async fn read_diff<F, Fut>(mut fetch: F) -> Result<PullRequestDiff, String>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<Value, String>>,
{
    let mut patch = String::new();
    let mut omitted = Vec::new();
    let mut cursor = None;
    for _ in 0..DIFF_PAGE_LIMIT {
        let page = fetch(cursor.take()).await?;
        patch.push_str(page["patch"].as_str().unwrap_or_default());
        omitted.extend(list(&page["omittedFileStats"], |stat| PullRequestFile {
            added: count(&stat["additions"]),
            removed: count(&stat["deletions"]),
            ..PullRequestFile::new(text(&stat["path"]))
        }));
        cursor = optional(&page["nextCursor"]);
        if cursor.is_none() {
            break;
        }
    }
    let mut files = files_of(&patch);
    files.extend(omitted);
    Ok(PullRequestDiff {
        files,
        more: cursor.is_some(),
    })
}

pub(crate) fn files_of(patch: &str) -> Vec<PullRequestFile> {
    let mut files: Vec<PullRequestFile> = Vec::new();
    let mut in_hunk = false;
    for line in patch.split_inclusive('\n') {
        if let Some(header) = line.strip_prefix("diff --git ") {
            let path = path_of(header.trim_end_matches(['\r', '\n']));
            if files.last().is_none_or(|file| file.path != path) {
                files.push(PullRequestFile::new(path));
            }
            in_hunk = false;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        file.patch.push_str(line);
        match line.as_bytes()[0] {
            b'@' if line.starts_with("@@") => in_hunk = true,
            b'+' if in_hunk => file.added += 1,
            b'-' if in_hunk => file.removed += 1,
            _ => {}
        }
    }
    files
}

fn path_of(header: &str) -> String {
    if let Some((_, quoted)) = header
        .strip_suffix('"')
        .and_then(|header| header.rsplit_once(" \"b/"))
    {
        return unquoted(quoted);
    }
    let same = header
        .split_at_checked(header.len() / 2)
        .and_then(|(old, new)| Some((old.strip_prefix("a/")?, new.strip_prefix(" b/")?)))
        .filter(|(old, new)| old == new);
    same.or_else(|| header.rsplit_once(" b/"))
        .map_or_else(String::new, |(_, path)| path.to_owned())
}

fn unquoted(quoted: &str) -> String {
    let mut bytes = Vec::with_capacity(quoted.len());
    let mut rest = quoted.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'\\' => match rest.next().unwrap_or(b'\\') {
                b'a' => 7,
                b'b' => 8,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 11,
                b'f' => 12,
                b'r' => b'\r',
                digit @ b'0'..=b'3' => rest.by_ref().take(2).fold(digit - b'0', |value, digit| {
                    value << 3 | (digit.wrapping_sub(b'0') & 7)
                }),
                other => other,
            },
            byte => byte,
        });
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
