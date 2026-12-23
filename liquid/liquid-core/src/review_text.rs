use std::collections::HashMap;
use std::sync::Arc;

use automerge::ChangeHash;

use crate::model::{self, BLOCKS};
use crate::revision::quoted;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Action, BlockId, BlockKind, Document, Error, PageId, Paragraph, TextStyle};

const NAMED: usize = 40;

#[derive(Clone)]
pub(crate) struct Touched {
    was: Option<Paragraph>,
    now: Option<Paragraph>,
    under: Option<String>,
}

pub(crate) type TouchedIn = Vec<(BlockId, Vec<Touched>)>;

fn excerpt(text: &str) -> String {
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
        let above = views.iter().take_while(|view| view.block != *block);
        let above: Vec<&BlockId> = above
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

    fn touched_text(
        &mut self,
        document: &Document,
        hash: &ChangeHash,
        last: &mut Option<(ChangeHash, BlockId, Vec<Paragraph>)>,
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
            let Some(after) = model::section_at(doc, block.as_str(), &[*hash]) else {
                touched = None;
                break;
            };
            let known = last
                .take()
                .filter(|(newest, of, _)| change.before.as_slice() == [*newest] && *of == block);
            let before = match known {
                Some((_, _, paragraphs)) => paragraphs,
                None => model::section_at(doc, block.as_str(), &change.before).unwrap_or_default(),
            };
            touched
                .get_or_insert_default()
                .push((block.clone(), compared(&before, &after)));
            *last = Some((*hash, block, after));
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
            let Some(found) = self.touched_text(document, hash, &mut seen.last)? else {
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
    last: Option<(ChangeHash, BlockId, Vec<Paragraph>)>,
    above: HashMap<BlockId, Option<String>>,
}
