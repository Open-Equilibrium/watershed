use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::Thread;
use super::record::{checkpoints, predecessor};
use crate::diff::{DiffFile, DiffSection, FileChange, FilePatch, TurnDiff, before_cut, split};
use crate::git::{count, text};
use crate::host::each;
use crate::t3::Projection;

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

impl Read {
    fn of(range: Range, result: &Value, listed: &BTreeMap<Option<String>, Vec<DiffFile>>) -> Self {
        let own = json!({"diff": result["diff"]});
        let mut read = Self {
            range,
            diff: TurnDiff::default(),
            patches: Vec::new(),
        };
        for section in std::iter::once(&own).chain(each(&result["repositories"])) {
            read.add(section, listed);
        }
        read
    }

    fn add(&mut self, section: &Value, listed: &BTreeMap<Option<String>, Vec<DiffFile>>) {
        let diff = section["diff"].as_str().unwrap_or_default();
        let repository_path = section["repositoryPath"].as_str().map(str::to_owned);
        let folder = match section["relativePath"].as_str() {
            None | Some(".") => String::new(),
            Some(folder) => folder.to_owned(),
        };
        let kept = before_cut(diff);
        let (mut files, mut patches): (Vec<_>, Vec<_>) = split(kept.unwrap_or(diff))
            .into_iter()
            .map(|(file, text)| (file, FilePatch { text, cut: false }))
            .unzip();
        if kept.is_some() {
            self.diff.incomplete = true;
            if let Some(last) = patches.last_mut() {
                last.cut = true;
            }
            let known: HashSet<String> = files.iter().map(|file| file.path.clone()).collect();
            for file in listed.get(&repository_path).into_iter().flatten() {
                if let Some(last) = files.last_mut().filter(|last| last.path == file.path) {
                    last.added = last.added.max(file.added);
                    last.removed = last.removed.max(file.removed);
                } else if !known.contains(&file.path) {
                    files.push(file.clone());
                    patches.push(FilePatch {
                        text: String::new(),
                        cut: true,
                    });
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

fn listed(
    projection: &Projection,
    turns: RangeInclusive<u64>,
) -> BTreeMap<Option<String>, Vec<DiffFile>> {
    let repositories: HashMap<&str, &str> = projection
        .scopes
        .iter()
        .filter_map(|scope| Some((scope["id"].as_str()?, scope["repositoryPath"].as_str()?)))
        .collect();
    let mut listed: BTreeMap<Option<String>, Vec<DiffFile>> = BTreeMap::new();
    let ended = projection.checkpoints.iter().filter(|checkpoint| {
        checkpoint["status"] == "ready"
            && projection
                .run(&checkpoint["runId"])
                .and_then(|run| run["ordinal"].as_u64())
                .is_some_and(|turn| turns.contains(&turn))
    });
    for checkpoint in ended {
        let scope = checkpoint["scopeId"]
            .as_str()
            .and_then(|id| repositories.get(id))
            .map(|path| (*path).to_owned());
        let files = listed.entry(scope).or_default();
        for file in each(&checkpoint["files"]) {
            let path = text(&file["path"]);
            files.retain(|known| known.path != path);
            files.push(DiffFile {
                path,
                previous_path: None,
                change: FileChange::of(&file["kind"]),
                added: count(&file["additions"]),
                removed: count(&file["deletions"]),
            });
        }
    }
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
        let listed = listed(&self.state().projection, first..=range.to);
        Ok(Read::of(range, &result, &listed))
    }
}
