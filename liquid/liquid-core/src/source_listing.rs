use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use icu_normalizer::ComposingNormalizer;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::source_file::read_capped;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{AreaId, Error, SourceEntry, SourceId};

const RULES: &str = ".gitignore";
const MAX_RULES: u64 = 1024 * 1024;
const RULES_AT_ONCE: usize = 1_000;
pub const MAX_LISTED: usize = 100_000;

#[derive(Clone, Default)]
pub(crate) struct Rules(Vec<Arc<Gitignore>>);

impl Rules {
    pub(crate) fn in_folder(&self, folder: &Path) -> Self {
        let mut rules = self.clone();
        rules.0.extend(rules_of(folder).into_iter().map(Arc::new));
        rules
    }

    pub(crate) fn leave_out(&self, path: &Path, folder: bool) -> bool {
        let path = composed(path);
        let levels = self.0.iter().rev();
        let mut found = levels.map(|level| level.matched(&path, folder));
        let deciding = found.find(|found| !found.is_none());
        deciding.is_some_and(|found| found.is_ignore())
    }

    pub(crate) fn along(base: &Path, inside: &Path) -> Result<Self, Error> {
        let mut rules = Self::default().in_folder(base);
        let mut at = base.to_path_buf();
        for part in inside.components() {
            at.push(part);
            let folder = at.symlink_metadata().is_ok_and(|found| found.is_dir());
            if rules.leave_out(&at, folder) {
                return Err(Error::NotFound);
            }
            if folder {
                rules = rules.in_folder(&at);
            }
        }
        Ok(rules)
    }
}

fn composed(path: &Path) -> PathBuf {
    path.to_str().map_or_else(
        || path.to_path_buf(),
        |path| {
            ComposingNormalizer::new_nfc()
                .normalize(path)
                .as_ref()
                .into()
        },
    )
}

fn rules_of(folder: &Path) -> Vec<Gitignore> {
    let path = folder.join(RULES);
    let fits = std::fs::symlink_metadata(&path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= MAX_RULES);
    let bytes = fits.then(|| read_capped(&path).ok()).flatten();
    let bytes = bytes.unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    let text = ComposingNormalizer::new_nfc().normalize(text);
    let folder = composed(folder);
    let lines: Vec<_> = text.lines().map(plain_braces).collect();
    let parts = lines.chunks(RULES_AT_ONCE).filter_map(|lines| {
        let mut rules = GitignoreBuilder::new(&folder);
        let as_git = cfg!(any(windows, target_os = "macos"));
        rules.case_insensitive(as_git).ok()?;
        for line in lines {
            let _ = rules.add_line(None, line);
        }
        rules.build().ok().filter(|rules| !rules.is_empty())
    });
    parts.collect()
}

fn plain_braces(line: &str) -> String {
    let mut escaped = false;
    let mut plain = String::with_capacity(line.len());
    for char in line.chars() {
        if !escaped && matches!(char, '{' | '}') {
            plain.push('\\');
        }
        escaped = char == '\\' && !escaped;
        plain.push(char);
    }
    plain
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListedFile {
    pub path: String,
    pub source: SourceId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub files: Vec<ListedFile>,
    pub more: bool,
}

pub fn list_files(
    roots: &[(SourceEntry, PathBuf)],
    opened: &[ListedFile],
    mut go_on: impl FnMut() -> bool,
) -> Option<Listed> {
    let mut found = Vec::new();
    let mut add = |source: &SourceId, path, name: &str| {
        let source = source.clone();
        let file = ListedFile { path, source };
        let last = opened.iter().position(|known| *known == file);
        found.push((last.unwrap_or(usize::MAX), name.to_lowercase(), file));
    };
    let mut folders = VecDeque::new();
    for (source, path) in roots {
        let Ok(base) = path.canonicalize() else {
            continue;
        };
        if base.is_dir() {
            folders.push_back((&source.id, base, String::new(), Rules::default()));
        } else {
            add(&source.id, String::new(), &source.name);
        }
    }
    let mut seen = 0;
    'listing: while let Some((source, folder, inside, above)) = folders.pop_front() {
        let rules = above.in_folder(&folder);
        let Ok(items) = std::fs::read_dir(&folder) else {
            continue;
        };
        for item in items.flatten() {
            if !go_on() {
                return None;
            }
            seen += 1;
            if seen > MAX_LISTED {
                break 'listing;
            }
            let (name, path) = (item.file_name(), item.path());
            let (Some(name), Ok(kind)) = (name.to_str(), item.file_type()) else {
                continue;
            };
            if name.starts_with('.') || rules.leave_out(&path, kind.is_dir()) {
                continue;
            }
            if kind.is_dir() {
                folders.push_back((source, path, format!("{inside}{name}/"), rules.clone()));
            } else if kind.is_file() {
                add(source, format!("{inside}{name}"), name);
            }
        }
    }
    found.sort_unstable();
    Some(Listed {
        files: found.into_iter().map(|(_, _, file)| file).collect(),
        more: seen > MAX_LISTED,
    })
}

impl<S: Store> Workspace<S> {
    pub fn listed_roots(&mut self, area: &AreaId) -> Result<Vec<(SourceEntry, PathBuf)>, Error> {
        let mut roots = Vec::new();
        for entry in self.sources(area)? {
            if let Some(path) = self.source_path(&entry.id)? {
                roots.push((entry, path.into()));
            }
        }
        Ok(roots)
    }
}
