use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::Thread;
use super::record::{checkpoints, predecessor};
use crate::diff::{
    DiffFile, DiffSection, FileChange, FilePatch, TurnDiff, is_cut, known_files, readable,
};
use crate::git::{count, text};
use crate::host::each;
use crate::t3::Projection;

type Listed = HashMap<Option<String>, Vec<DiffFile>>;

pub(super) type Held = Arc<Mutex<Option<Read>>>;

#[derive(Clone, PartialEq)]
struct Range {
    from: u64,
    to: u64,
    ignore_whitespace: bool,
    ends: [Value; 2],
}

pub(super) struct Read {
    range: Range,
    diff: TurnDiff,
    patches: Vec<Vec<FilePatch>>,
}

fn sections(result: &Value) -> impl Iterator<Item = &Value> {
    std::iter::once(result).chain(each(&result["repositories"]))
}

fn diff_of(section: &Value) -> &str {
    section["diff"].as_str().unwrap_or_default()
}

impl Read {
    fn of(range: Range, result: &Value, listed: &Listed) -> Self {
        let mut read = Self {
            range,
            diff: TurnDiff::default(),
            patches: Vec::new(),
        };
        for section in sections(result) {
            read.add(section, listed);
        }
        read
    }

    fn add(&mut self, section: &Value, listed: &Listed) {
        let diff = diff_of(section);
        let repository_path = section["repositoryPath"].as_str().map(str::to_owned);
        let folder = match section["relativePath"].as_str() {
            None | Some(".") => String::new(),
            Some(folder) => folder.to_owned(),
        };
        let (mut files, mut patches): (Vec<_>, Vec<_>) = known_files(diff).into_iter().unzip();
        if is_cut(diff) {
            self.diff.incomplete = true;
            let known: HashMap<String, usize> = files
                .iter()
                .enumerate()
                .map(|(index, file)| (file.path.clone(), index))
                .collect();
            for file in listed.get(&repository_path).into_iter().flatten() {
                match known.get(&file.path) {
                    Some(&index) if patches[index].cut => {
                        files[index].added = files[index].added.max(file.added);
                        files[index].removed = files[index].removed.max(file.removed);
                    }
                    Some(_) => {}
                    None => {
                        files.push(file.clone());
                        patches.push(FilePatch {
                            text: String::new(),
                            cut: true,
                        });
                    }
                }
            }
        }
        if files.is_empty() {
            return;
        }
        if !folder.is_empty() {
            for file in &mut files {
                file.path = format!("{folder}/{}", file.path);
            }
        }
        self.diff.sections.push(DiffSection {
            repository_path,
            name: text(&section["name"]),
            folder,
            files,
        });
        self.patches.push(patches);
    }

    fn patch(&self, path: &str) -> FilePatch {
        let sections = self.diff.sections.iter().zip(&self.patches);
        sections
            .flat_map(|(section, patches)| section.files.iter().zip(patches))
            .find(|(file, _)| file.path == path)
            .map(|(_, patch)| patch.clone())
            .unwrap_or_default()
    }
}

fn checkpoint_files(
    projection: &Projection,
    turns: RangeInclusive<u64>,
) -> Vec<(Option<String>, Value)> {
    let repositories: HashMap<&str, &str> = projection
        .scopes
        .iter()
        .filter_map(|scope| Some((scope["id"].as_str()?, scope["repositoryPath"].as_str()?)))
        .collect();
    let ended = projection.checkpoints.iter().filter(|checkpoint| {
        checkpoint["status"] == "ready"
            && projection
                .run(&checkpoint["runId"])
                .and_then(|run| run["ordinal"].as_u64())
                .is_some_and(|turn| turns.contains(&turn))
    });
    ended
        .map(|checkpoint| {
            let scope = checkpoint["scopeId"].as_str();
            let repository = scope.and_then(|id| repositories.get(id));
            let repository = repository.map(|path| (*path).to_owned());
            (repository, checkpoint["files"].clone())
        })
        .collect()
}

fn listed(checkpoints: Vec<(Option<String>, Value)>) -> Listed {
    let mut seen: HashMap<Option<String>, HashSet<String>> = HashMap::new();
    let mut listed = Listed::new();
    for (repository, files) in checkpoints.into_iter().rev() {
        let seen = seen.entry(repository.clone()).or_default();
        let listed = listed.entry(repository).or_default();
        for file in files.as_array().into_iter().flatten().rev() {
            let path = text(&file["path"]);
            if seen.insert(path.clone()) {
                listed.push(DiffFile {
                    path,
                    previous_path: None,
                    change: FileChange::of(&file["kind"]),
                    added: count(&file["additions"]),
                    removed: count(&file["deletions"]),
                });
            }
        }
    }
    listed.values_mut().for_each(|files| files.reverse());
    listed
}

impl Thread {
    pub async fn diff(
        &self,
        from: u64,
        to: u64,
        ignore_whitespace: bool,
    ) -> Result<TurnDiff, String> {
        let range = self.range(from, to, ignore_whitespace);
        let mut held = self.diffs.lock().await;
        let read = self.read_diff(from, range).await?;
        let diff = read.diff.clone();
        *held = Some(read);
        Ok(diff)
    }

    pub async fn file_patch(
        &self,
        from: u64,
        to: u64,
        path: &str,
        ignore_whitespace: bool,
    ) -> Result<FilePatch, String> {
        readable(path)?;
        let range = self.range(from, to, ignore_whitespace);
        let mut held = self.diffs.lock().await;
        if let Some(read) = held.as_ref().filter(|read| read.range == range) {
            return Ok(read.patch(path));
        }
        let read = self.read_diff(from, range).await?;
        let patch = read.patch(path);
        *held = Some(read);
        Ok(patch)
    }

    fn range(&self, from: u64, to: u64, ignore_whitespace: bool) -> Range {
        let state = self.state();
        let projection = &state.projection;
        let mut ended = checkpoints(projection, &["ready"]);
        if !ended.contains_key(&to) {
            ended = checkpoints(projection, &["ready", "missing"]);
        }
        let from = predecessor(projection, &ended, from);
        let end = |turn| {
            ended
                .get(&turn)
                .map_or(Value::Null, |checkpoint| checkpoint["id"].clone())
        };
        Range {
            from,
            to,
            ignore_whitespace,
            ends: [end(from), end(to)],
        }
    }

    async fn read_diff(&self, first: u64, range: Range) -> Result<Read, String> {
        let result = self
            .client
            .call(
                "orchestration.getTurnDiff",
                json!({
                    "threadId": self.id,
                    "fromTurnCount": range.from,
                    "toTurnCount": range.to,
                    "ignoreWhitespace": range.ignore_whitespace,
                }),
            )
            .await?;
        let cut = sections(&result).any(|section| is_cut(diff_of(section)));
        let checkpoints = if cut {
            checkpoint_files(&self.state().projection, first..=range.to)
        } else {
            Vec::new()
        };
        Ok(Read::of(range, &result, &listed(checkpoints)))
    }
}
