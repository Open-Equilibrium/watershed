use std::sync::{Arc, Mutex, Weak};

use liquid_core::{AreaId, BlockId, PageId};

use super::history::BridgePending;
use super::replica::LiquidWorkspace;
use super::section::BridgeParagraph;
use super::workspace::{BridgePage, MAX_WINDOW};
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::{Inner, locked, state_of};

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePart {
    pub at: u32,
    pub removed: u32,
    pub more: bool,
    pub pages: Vec<BridgePage>,
    pub paragraphs: Vec<BridgeParagraph>,
    pub pending: Vec<BridgePending>,
}

enum Given {
    Pages(AreaId, Vec<BridgePage>),
    Section(PageId, BlockId, Vec<BridgeParagraph>),
    Pending(Vec<BridgePending>),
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
        let mut inner = state_of(&shared)?;
        let workspace = &mut inner.workspace;
        let read = match &mut *given {
            Given::Pages(area, given) => {
                let now = workspace.pages(area).map_err(message)?.mirror();
                let (part, pages) = part(given, now);
                BridgePart { pages, ..part }
            }
            Given::Section(page, block, given) => {
                let now = workspace.section(page, block).map_err(message)?;
                let (part, paragraphs) = part(given, now.unwrap_or_default().mirror());
                BridgePart { paragraphs, ..part }
            }
            Given::Pending(given) => {
                let now = workspace.to_review().map_err(message)?.mirror();
                let (part, pending) = part(given, now);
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
        Ok(self.reader(Given::Pages(given(&area, "area")?, Vec::new())))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn section_reader(&self, page: String, block: String) -> Result<BridgeReader, String> {
        let (page, block) = (given(&page, "page")?, given(&block, "block")?);
        Ok(self.reader(Given::Section(page, block, Vec::new())))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn pending_reader(&self) -> BridgeReader {
        self.reader(Given::Pending(Vec::new()))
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

pub(crate) fn part<T: Clone + PartialEq>(
    given: &mut Vec<T>,
    mut now: Vec<T>,
) -> (BridgePart, Vec<T>) {
    let at = same(given.iter().zip(&now));
    let end = same(given[at..].iter().rev().zip(now[at..].iter().rev()));
    now.truncate(now.len() - end);
    let mut changed = now.split_off(at);
    let most = MAX_WINDOW as usize;
    let more = changed.len() > most;
    changed.truncate(most);
    let until = given.len() - end;
    drop(given.splice(at..until, changed.iter().cloned()));
    let part = BridgePart {
        at: at as u32,
        removed: (until - at) as u32,
        more,
        pages: Vec::new(),
        paragraphs: Vec::new(),
        pending: Vec::new(),
    };
    (part, changed)
}
