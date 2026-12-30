use std::collections::HashMap;
use std::sync::Arc;

use automerge::{AutoCommit, ChangeHash};

use crate::model::{self, BLOCKS};
use crate::review_replay::{Replay, replayed};
use crate::section::VALUE;
use crate::store::Store;
use crate::told_name::quoted;
use crate::workspace::Workspace;
use crate::{Action, BlockId, BlockKind, Document, Error, PageId, Paragraph, TextStyle};

const NAMED: usize = 40;

#[cfg(test)]
thread_local! {
    pub(crate) static TEXTS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone)]
pub(crate) struct Touched {
    pub(crate) was: Option<Paragraph>,
    pub(crate) now: Option<Paragraph>,
    pub(crate) under: Option<String>,
}

pub(crate) type TouchedIn = Vec<(BlockId, Vec<Touched>)>;

pub(crate) fn excerpt(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(NAMED) {
        Some((cut, _)) => {
            let cut = text[..cut].rfind(' ').unwrap_or(cut);
            format!("“{}…”", &text[..cut])
        }
        None => quoted(text),
    }
}

fn is_heading(paragraph: &Paragraph) -> bool {
    matches!(paragraph.style, TextStyle::Heading(_)) && !paragraph.text().trim().is_empty()
}

fn compared(before: &[Paragraph], after: &[Paragraph]) -> Vec<Touched> {
    let old: HashMap<&str, &Paragraph> = before.iter().map(|was| (was.id.as_str(), was)).collect();
    let mut found = Vec::new();
    let mut under = None;
    let mut kept: HashMap<&str, Option<String>> = HashMap::new();
    for now in after {
        let was = old.get(now.id.as_str()).copied();
        if was != Some(now) && (was.is_some() || !now.text().trim().is_empty()) {
            found.push(Touched {
                was: was.cloned(),
                now: Some(now.clone()),
                under: under.clone(),
            });
        }
        if is_heading(now) {
            under = Some(now.text());
        }
        kept.insert(now.id.as_str(), under.clone());
    }
    let mut under = None;
    for was in before {
        match kept.get(was.id.as_str()) {
            Some(heading) => under.clone_from(heading),
            None if was.text().trim().is_empty() => {}
            None => found.push(Touched {
                was: Some(was.clone()),
                now: None,
                under: under.clone(),
            }),
        }
    }
    found
}

pub(crate) fn read_twice(
    doc: &AutoCommit,
    block: &BlockId,
    before: &[ChangeHash],
    hash: &ChangeHash,
) -> Option<Vec<Touched>> {
    #[cfg(test)]
    TEXTS_READ.set(TEXTS_READ.get() + 1);
    let after = model::section_at(doc, block.as_str(), &[*hash])?;
    let before = model::section_at(doc, block.as_str(), before).unwrap_or_default();
    Some(compared(&before, &after))
}

fn title(touched: &[Touched]) -> Option<String> {
    let [first, rest @ ..] = touched else {
        return None;
    };
    let shared = rest.iter().all(|other| other.under == first.under);
    let under = first.under.as_deref().filter(|_| shared);
    let under = under.map_or_else(String::new, |under| format!(" under {}", quoted(under)));
    let count = touched.len();
    let every = |fits: fn(&Touched) -> bool| touched.iter().all(fits);
    Some(match (first, rest.is_empty()) {
        (
            Touched {
                was: Some(was),
                now: Some(now),
                ..
            },
            true,
        ) if is_heading(now) => {
            let what = if is_heading(was) { "Changed" } else { "Made" };
            match what {
                "Changed" => format!("Changed the heading {}", quoted(&now.text())),
                _ => format!("Made a heading of {}", excerpt(&now.text())),
            }
        }
        (
            Touched {
                was: Some(_),
                now: Some(_),
                ..
            },
            true,
        ) => format!("Changed a paragraph{under}"),
        (Touched { was: None, .. }, true) => format!("Added a paragraph{under}"),
        (
            Touched {
                was: Some(was),
                now: None,
                ..
            },
            true,
        ) => {
            format!("Deleted the paragraph {}{under}", excerpt(&was.text()))
        }
        _ if every(|one| one.was.is_none()) => format!("Added {count} paragraphs{under}"),
        _ if every(|one| one.now.is_none()) => format!("Deleted {count} paragraphs{under}"),
        _ => format!("Changed {count} paragraphs{under}"),
    })
}

impl<S: Store> Workspace<S> {
    fn heading_above(&mut self, page: &PageId, block: &BlockId) -> Result<Option<String>, Error> {
        let views = self.views(page, 0, usize::MAX)?;
        let Some(at) = views.iter().position(|view| view.block == *block) else {
            return Ok(None);
        };
        let above: Vec<&BlockId> = views[..at]
            .iter()
            .filter(|view| view.kind == BlockKind::Section)
            .map(|view| &view.block)
            .collect();
        let doc = self.doc(&Document::Page(page.clone()))?;
        for block in above.into_iter().rev() {
            let paragraphs = model::section(doc, block.as_str()).unwrap_or_default();
            if let Some(heading) = paragraphs.iter().rfind(|paragraph| is_heading(paragraph)) {
                return Ok(Some(heading.text()));
            }
        }
        Ok(None)
    }

    pub(crate) fn touched_text(
        &mut self,
        document: &Document,
        hash: &ChangeHash,
        replays: &mut HashMap<BlockId, Option<Replay>>,
    ) -> Result<Option<Arc<TouchedIn>>, Error> {
        if let Some(known) = self.reviewed.texts.get(hash) {
            return Ok(known.clone());
        }
        let change = self.compared(document, hash)?;
        let mut blocks: Vec<BlockId> = Vec::new();
        for path in &change.paths {
            if let [blocks_key, block, ..] = path.as_slice()
                && blocks_key == BLOCKS
                && blocks.iter().all(|known| known.as_str() != block)
            {
                blocks.push(BlockId::stored(block));
            }
        }
        let doc = self.doc(document)?;
        let mut touched = Some(TouchedIn::new());
        for block in blocks {
            let replay = replays.entry(block.clone()).or_default();
            if let Some(replayed) = replayed(doc, block.as_str(), hash, replay) {
                let found = compared(&replayed.before, &replayed.after);
                let sides = found.iter().flat_map(|one| [&one.was, &one.now]);
                let told: Vec<&Paragraph> = sides.flatten().collect();
                let headings = found.iter().filter_map(|one| one.under.as_deref());
                if replayed.is_told_by(&told)
                    && !headings.into_iter().any(|under| under.contains(VALUE))
                {
                    touched.get_or_insert_default().push((block, found));
                    continue;
                }
            }
            let Some(found) = read_twice(doc, &block, &change.before, hash) else {
                touched = None;
                break;
            };
            touched.get_or_insert_default().push((block, found));
        }
        let touched = touched.map(Arc::new);
        self.reviewed.texts.insert(*hash, touched.clone());
        Ok(touched)
    }

    pub(crate) fn text_title(
        &mut self,
        action: &Action,
        seen: &mut SeenText,
    ) -> Result<Option<String>, Error> {
        let mut touched = Vec::new();
        for (document, hash) in &action.changes {
            let page = match document {
                Document::Page(page) => page.clone(),
                Document::Workspace => continue,
                _ => return Ok(None),
            };
            let Some(found) = self.touched_text(document, hash, &mut seen.replays)? else {
                return Ok(None);
            };
            for (block, paragraphs) in found.iter() {
                if !seen.above.contains_key(block) {
                    let above = self.heading_above(&page, block)?;
                    seen.above.insert(block.clone(), above);
                }
                let above = &seen.above[block];
                touched.extend(paragraphs.iter().cloned().map(|mut paragraph| {
                    if paragraph.under.is_none() {
                        paragraph.under.clone_from(above);
                    }
                    paragraph
                }));
            }
        }
        Ok(title(&touched))
    }
}

#[derive(Default)]
pub(crate) struct SeenText {
    replays: HashMap<BlockId, Option<Replay>>,
    above: HashMap<BlockId, Option<String>>,
}
