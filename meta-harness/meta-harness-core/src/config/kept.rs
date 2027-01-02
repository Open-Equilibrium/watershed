use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::homes::{Homes, OVERRIDE, failed, real_folder};
use super::{
    ApplyReport, Block, BlockKind, BlockReport, BlockState, Blocks, Change, Choices, MAX_TEXT,
    check_text,
};

const KEPT: &str = "kept";
const ANSWERED: &str = "-answered";

pub(super) fn keep(home: &Path, path: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    let within = path.strip_prefix(home).expect("a path in the home");
    let kept = home.join(KEPT);
    real_folder(&kept)?;
    let copies = copies(&kept);
    let last = copies.iter().map(|(number, _)| *number).max();
    let folder = kept.join((last.unwrap_or_default() + 1).to_string());
    let copy = folder.join(within);
    let parent = copy.parent().expect("a copy has a folder");
    std::fs::create_dir_all(parent).map_err(|e| failed(parent, &e))?;
    std::fs::rename(path, &copy).map_err(|e| failed(path, &e))?;
    let same = |earlier: &PathBuf| {
        let earlier = std::fs::read(earlier.join(within));
        earlier.is_ok_and(|earlier| std::fs::read(&copy).is_ok_and(|copy| copy == earlier))
    };
    if copies.iter().any(|(_, earlier)| same(earlier)) {
        return std::fs::remove_dir_all(&folder).map_err(|e| failed(&folder, &e));
    }
    eprintln!(
        "meta: {} was not from Meta-Harness and is kept at {}.",
        path.display(),
        copy.display()
    );
    Ok(())
}

fn copies(kept: &Path) -> Vec<(u64, PathBuf)> {
    let entries = std::fs::read_dir(kept).into_iter().flatten().flatten();
    let numbered = entries.filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let number = name.strip_suffix(ANSWERED).unwrap_or(&name).parse().ok()?;
        Some((number, entry.path()))
    });
    let mut copies: Vec<_> = numbered.collect();
    copies.sort();
    copies
}

fn without(mut text: String, blocks: &Blocks) -> String {
    for own in blocks.instructions.values().map(|own| own.trim()) {
        let whole = |at: &usize| {
            let (before, after) = (&text[..*at], &text[at + own.len()..]);
            (before.is_empty() || before.ends_with('\n'))
                && (after.is_empty() || after.starts_with(['\n', '\r']))
        };
        let found = text.match_indices(own).map(|(at, _)| at).find(whole);
        if let Some(at) = found.filter(|_| !own.is_empty()) {
            text.replace_range(at..at + own.len(), "");
        }
    }
    text.trim().to_owned()
}

struct Written {
    copy: PathBuf,
    file: &'static str,
    text: String,
}

impl Homes {
    fn written(&self, blocks: &Blocks) -> Vec<Written> {
        let mut found = Vec::new();
        for (harness, home) in self.all() {
            for (_, copy) in copies(&home.join(KEPT)) {
                if copy.to_string_lossy().ends_with(ANSWERED) {
                    continue;
                }
                let file = if harness == super::instance_homes::Harness::Codex
                    && copy.join(OVERRIDE).is_file()
                {
                    OVERRIDE
                } else {
                    harness.instructions()
                };
                let path = copy.join(file);
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let text = String::from_utf8(bytes).ok();
                let text = text.filter(|text| check_text(file, text, MAX_TEXT).is_ok());
                let text = match text {
                    Some(text) => without(text, blocks),
                    None => format!("The text is kept at {}.", path.display()),
                };
                if !text.is_empty() {
                    found.push(Written { copy, file, text });
                }
            }
        }
        found
    }

    pub fn report_written(&self, report: &mut ApplyReport, blocks: &Blocks) {
        let (mut told, mut named) = (BTreeSet::new(), BTreeSet::new());
        named.extend(report.blocks.iter().map(|entry| entry.block.name.clone()));
        for Written { file, text, .. } in self.written(blocks) {
            if !told.insert(text.clone()) {
                continue;
            }
            let numbered = (2..).map(|number| format!("{file} {number}"));
            let mut names = std::iter::once(file.to_owned()).chain(numbered);
            let name = names
                .find(|name| named.insert(name.clone()))
                .expect("a free name");
            report.blocks.push(BlockReport {
                block: Block {
                    kind: BlockKind::Instruction,
                    name: name.clone(),
                },
                state: BlockState::Differs(Change::Instruction {
                    name,
                    text: Some(text),
                }),
            });
        }
    }

    pub fn take_answers(&self, choices: &mut Choices, blocks: &Blocks) -> Vec<PathBuf> {
        let mut written = self.written(blocks);
        let about = |seen: &Change, found: &Written| match seen {
            Change::Instruction { name, text } => {
                text.as_ref() == Some(&found.text) && !blocks.instructions.contains_key(name)
            }
            _ => false,
        };
        written.retain(|found| choices.seen.iter().any(|seen| about(seen, found)));
        let seen = &mut choices.seen;
        seen.retain(|seen| !written.iter().any(|found| about(seen, found)));
        written.into_iter().map(|found| found.copy).collect()
    }
}

pub(crate) fn answered(copies: &[PathBuf]) {
    for copy in copies {
        let mut name = copy.clone().into_os_string();
        name.push(ANSWERED);
        if let Err(error) = std::fs::rename(copy, name) {
            eprintln!("meta: {}", failed(copy, &error));
        }
    }
}
