use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};

use liquid_core::{AreaId, BlockId, PageId};

use super::history::BridgePending;
use super::replica::LiquidWorkspace;
use super::section::BridgeParagraph;
use super::workspace::{BridgePage, MAX_WINDOW};
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::{Inner, locked, open_state};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BridgePart {
    pub revision: i64,
    pub at: u32,
    pub removed: u32,
    pub more: bool,
    pub pages: Vec<BridgePage>,
    pub paragraphs: Vec<BridgeParagraph>,
    pub pending: Vec<BridgePending>,
}

enum Given {
    Pages(AreaId, Kept<BridgePage>),
    Section(PageId, BlockId, Kept<BridgeParagraph>),
    Pending(Kept<BridgePending>),
}

pub(crate) struct Kept<T> {
    given: Vec<T>,
    rest: Option<Rest<T>>,
}

struct Rest<T> {
    changes: u64,
    at: usize,
    items: VecDeque<T>,
}

#[flutter_rust_bridge::frb(opaque)]
pub struct BridgeReader {
    inner: Weak<Mutex<Inner>>,
    given: Mutex<Given>,
}

impl BridgeReader {
    pub fn read(&self) -> Result<BridgePart, String> {
        let shared = self.inner.upgrade().ok_or("the Workspace is closed")?;
        let mut given = locked(&self.given);
        let mut inner = open_state(&shared)?;
        let typing = inner.workspace.typing_rests_in().is_some();
        if !(typing && matches!(*given, Given::Section(..))) {
            inner.try_finish_typing();
        }
        let changes = inner.subscriptions.changes();
        let workspace = &mut inner.workspace;
        let read = match &mut *given {
            Given::Pages(area, kept) => {
                let (part, pages) = kept.part(changes, || {
                    Ok(workspace.pages(area).map_err(message)?.mirror())
                })?;
                BridgePart {
                    revision: workspace.edit_revision(),
                    pages,
                    ..part
                }
            }
            Given::Section(page, block, kept) => {
                let (part, paragraphs) = kept.part(changes, || {
                    let now = workspace.section(page, block).map_err(message)?;
                    Ok(now.unwrap_or_default().mirror())
                })?;
                BridgePart { paragraphs, ..part }
            }
            Given::Pending(kept) => {
                let (part, pending) = kept.part(changes, || {
                    Ok(workspace.to_review().map_err(message)?.mirror())
                })?;
                BridgePart { pending, ..part }
            }
        };
        inner.release_unfollowed();
        Ok(read)
    }
}

impl LiquidWorkspace {
    #[flutter_rust_bridge::frb(sync)]
    pub fn pages_reader(&self, area: String) -> Result<BridgeReader, String> {
        Ok(self.reader(Given::Pages(given(&area, "area")?, Kept::default())))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn section_reader(&self, page: String, block: String) -> Result<BridgeReader, String> {
        let (page, block) = (given(&page, "page")?, given(&block, "block")?);
        Ok(self.reader(Given::Section(page, block, Kept::default())))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn pending_reader(&self) -> BridgeReader {
        self.reader(Given::Pending(Kept::default()))
    }

    fn reader(&self, given: Given) -> BridgeReader {
        BridgeReader {
            inner: Arc::downgrade(&self.inner),
            given: Mutex::new(given),
        }
    }
}

fn same<'a, T: PartialEq + 'a>(pairs: impl Iterator<Item = (&'a T, &'a T)>) -> usize {
    pairs.take_while(|(given, now)| given == now).count()
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            given: Vec::new(),
            rest: None,
        }
    }
}

impl<T: Clone + PartialEq> Kept<T> {
    pub(crate) fn part(
        &mut self,
        changes: u64,
        read: impl FnOnce() -> Result<Vec<T>, String>,
    ) -> Result<(BridgePart, Vec<T>), String> {
        let rest = self.rest.take().filter(|rest| rest.changes == changes);
        let (at, removed, mut items) = match rest {
            Some(rest) => (rest.at, 0, rest.items),
            None => self.changed(read()?),
        };
        let part: Vec<T> = items
            .drain(..items.len().min(MAX_WINDOW as usize))
            .collect();
        drop(self.given.splice(at..at + removed, part.iter().cloned()));
        let more = !items.is_empty();
        self.rest = more.then(|| Rest {
            changes,
            at: at + part.len(),
            items,
        });
        let read = BridgePart {
            at: at as u32,
            removed: removed as u32,
            more,
            ..BridgePart::default()
        };
        Ok((read, part))
    }

    fn changed(&self, mut now: Vec<T>) -> (usize, usize, VecDeque<T>) {
        let given = &self.given;
        let at = same(given.iter().zip(&now));
        let end = same(given[at..].iter().rev().zip(now[at..].iter().rev()));
        now.truncate(now.len() - end);
        (at, given.len() - end - at, now.split_off(at).into())
    }
}
