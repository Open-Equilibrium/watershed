use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use liquid_core::{AreaId, BlockId, PageId, VersionWalk, Workspace};

use super::history::{BridgePending, BridgeVersion};
use super::replica::LiquidWorkspace;
use super::section::BridgeParagraph;
use super::workspace::{BridgePage, MAX_WINDOW};
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::replica_store::Replica;
use crate::state::{Inner, locked, open_state};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BridgePart {
    pub at: u32,
    pub removed: u32,
    pub more: bool,
    pub pages: Vec<BridgePage>,
    pub paragraphs: Vec<BridgeParagraph>,
    pub pending: Vec<BridgePending>,
    pub versions: Vec<BridgeVersion>,
}

pub(crate) const STEP: usize = 256;
const BETWEEN: Duration = Duration::from_millis(1);

enum Given {
    Pages(AreaId, Kept<BridgePage>),
    Section(PageId, BlockId, Kept<BridgeParagraph>),
    Pending(Kept<BridgePending>),
    Versions(Box<Versions>),
}

struct Versions {
    page: PageId,
    walk: Option<VersionWalk>,
    given: u32,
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
        loop {
            if let Some(part) = self.step()? {
                return Ok(part);
            }
            std::thread::sleep(BETWEEN);
        }
    }

    fn step(&self) -> Result<Option<BridgePart>, String> {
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
                Some(BridgePart { pages, ..part })
            }
            Given::Section(page, block, kept) => {
                let (part, paragraphs) = kept.part(changes, || {
                    let now = workspace.section(page, block).map_err(message)?;
                    Ok(now.unwrap_or_default().mirror())
                })?;
                Some(BridgePart { paragraphs, ..part })
            }
            Given::Pending(kept) => {
                let (part, pending) = kept.part(changes, || {
                    Ok(workspace.to_review().map_err(message)?.mirror())
                })?;
                Some(BridgePart { pending, ..part })
            }
            Given::Versions(versions) => versions.step(workspace)?,
        };
        inner.release_unfollowed();
        Ok(read)
    }
}

impl Versions {
    fn step(&mut self, workspace: &mut Workspace<Replica>) -> Result<Option<BridgePart>, String> {
        let walk = match &mut self.walk {
            Some(walk) => walk,
            none => none.insert(workspace.walk_versions(&self.page).map_err(message)?),
        };
        let versions = workspace.next_versions(walk, STEP).map_err(message)?;
        let more = !walk.ended();
        if versions.is_empty() && more {
            return Ok(None);
        }
        let at = self.given;
        self.given += versions.len() as u32;
        Ok(Some(BridgePart {
            at,
            more,
            versions: versions.mirror(),
            ..BridgePart::default()
        }))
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

    #[flutter_rust_bridge::frb(sync)]
    pub fn versions_reader(&self, page: String) -> Result<BridgeReader, String> {
        Ok(self.reader(Given::Versions(Box::new(Versions {
            page: given(&page, "page")?,
            walk: None,
            given: 0,
        }))))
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
