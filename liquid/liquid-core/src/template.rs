use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::AutoCommit;
use serde::{Deserialize, Serialize};

use crate::{AreaId, AutomationId, AutomationSetup, BlockId, Error, PageId, RoleId, RowId};

const ID: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copied {
    pub pages: bool,
    pub tables: Vec<CopiedPart>,
    pub apps: Vec<CopiedPart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiedPart {
    pub part: BlockId,
    pub rows: bool,
}

impl Copied {
    pub(crate) fn add(&mut self, more: &Self) {
        self.pages |= more.pages;
        self.tables.extend(more.tables.iter().cloned());
        self.apps.extend(more.apps.iter().cloned());
    }

    pub(crate) fn leave(&mut self, less: &Self) {
        let leave = |from: &mut Vec<CopiedPart>, less: &[CopiedPart]| {
            let less: HashSet<&BlockId> = less.iter().map(|part| &part.part).collect();
            from.retain(|part| !less.contains(&part.part));
        };
        leave(&mut self.tables, &less.tables);
        leave(&mut self.apps, &less.apps);
    }
}

#[derive(Clone)]
pub(crate) enum Kept {
    All,
    None,
    Rows(HashSet<RowId>),
}

impl Kept {
    pub(crate) fn keeps(&self, row: &RowId) -> bool {
        match self {
            Self::All => true,
            Self::None => false,
            Self::Rows(rows) => rows.contains(row),
        }
    }

    pub(crate) fn of<'a>(kept: &'a [(BlockId, Self)], table: &BlockId) -> Option<&'a Self> {
        let found = kept.iter().find(|(known, _)| known == table);
        found.map(|(_, kept)| kept)
    }
}

pub(crate) struct Renamed {
    pub(crate) origin: String,
    pub(crate) old: String,
    pub(crate) new: String,
}

#[derive(Default)]
pub(crate) struct Definition {
    pub(crate) pages: Vec<PagePart>,
    pub(crate) tables: Vec<TablePart>,
    pub(crate) apps: Vec<AppPart>,
    pub(crate) automations: Vec<AutomationPart>,
    pub(crate) outside: BTreeSet<String>,
    pub(crate) renamed: Vec<Renamed>,
    pub(crate) sources: BTreeSet<String>,
    pub(crate) stays: Staying,
}

#[derive(Default)]
pub(crate) struct Staying {
    pub(crate) names: Names,
    pub(crate) pages: Vec<PageId>,
    pub(crate) tables: Vec<BlockId>,
    pub(crate) shows: Vec<(BlockId, PageId)>,
    pub(crate) apps: Vec<BlockId>,
    pub(crate) automations: Vec<(AutomationId, Option<AutomationSetup>)>,
}

pub(crate) struct PagePart {
    pub(crate) id: PageId,
    pub(crate) parent: Option<PageId>,
    pub(crate) title: String,
    pub(crate) icon: String,
    pub(crate) template: bool,
    pub(crate) doc: AutoCommit,
}

pub(crate) struct TablePart {
    pub(crate) id: BlockId,
    pub(crate) name: String,
    pub(crate) icon: String,
    pub(crate) app: Option<BlockId>,
    pub(crate) template: Option<PageId>,
    pub(crate) doc: AutoCommit,
    pub(crate) pages: Vec<RowPart>,
}

pub(crate) struct RowPart {
    pub(crate) row: RowId,
    pub(crate) doc: AutoCommit,
}

pub(crate) struct AppPart {
    pub(crate) id: BlockId,
    pub(crate) doc: AutoCommit,
}

pub(crate) struct AutomationPart {
    pub(crate) area: AreaId,
    pub(crate) setup: AutomationSetup,
    pub(crate) role: RoleId,
}

#[derive(Clone, Default)]
pub(crate) struct Names {
    fresh: HashMap<String, String>,
    templates: HashMap<String, String>,
    rowless: HashSet<String>,
    outside: RefCell<BTreeSet<String>>,
}

impl Names {
    pub(crate) fn set(&mut self, name: &str, id: &str) {
        self.fresh.insert(name.to_owned(), id.to_owned());
    }

    pub(crate) fn keep(&mut self, name: &str) {
        self.set(name, name);
    }

    pub(crate) fn block(&mut self, name: &BlockId) -> Result<(), Error> {
        if !self.fresh.contains_key(name.as_str()) {
            self.set(name.as_str(), BlockId::new()?.as_str());
        }
        Ok(())
    }

    pub(crate) fn knows(&self, name: &str) -> bool {
        self.fresh.contains_key(name)
    }

    pub(crate) fn renames(&self, name: &str) -> bool {
        self.fresh.get(name).is_some_and(|id| id != name)
    }

    pub(crate) fn without_rows(&mut self, table: &BlockId) {
        self.rowless.insert(table.to_string());
    }

    pub(crate) fn keeps_rows(&self, table: &str) -> bool {
        !self.rowless.contains(table)
    }

    pub(crate) fn of(&self, name: &str) -> String {
        match self.fresh.get(name) {
            Some(id) => id.clone(),
            None => {
                self.outside.borrow_mut().insert(name.to_owned());
                name.to_owned()
            }
        }
    }

    pub(crate) fn template(&self, page: &PageId) -> PageId {
        let known = self.templates.get(page.as_str());
        let known = known.or_else(|| self.fresh.get(page.as_str()));
        known.map_or_else(|| page.clone(), |id| PageId::stored(id))
    }

    pub(crate) fn set_template(&mut self, page: &PageId, id: &PageId) {
        self.templates.insert(page.to_string(), id.to_string());
    }

    pub(crate) fn or(&mut self, others: &Self, besides: &HashSet<BlockId>) {
        for (name, id) in &others.fresh {
            if !self.fresh.contains_key(name) && !besides.contains(&BlockId::stored(name)) {
                self.set(name, id);
            }
        }
    }

    pub(crate) fn within(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut kept = 0;
        let mut at = 0;
        let bytes = text.as_bytes();
        while at < bytes.len() {
            let run = bytes[at..]
                .iter()
                .take_while(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                .count();
            if run == ID {
                out.push_str(&text[kept..at]);
                out.push_str(&self.of(&text[at..at + ID]));
                kept = at + ID;
            }
            at += run.max(1);
        }
        out.push_str(&text[kept..]);
        out
    }

    pub(crate) fn with_origins(&self, held: &BTreeMap<String, String>) -> Self {
        let mut fresh = self.fresh.clone();
        let mut rowless = self.rowless.clone();
        for (origin, copy) in held {
            if let Some(id) = self.fresh.get(copy) {
                if self.rowless.contains(copy) && !fresh.contains_key(origin) {
                    rowless.insert(origin.clone());
                }
                fresh.entry(origin.clone()).or_insert_with(|| id.clone());
            }
        }
        Self {
            fresh,
            templates: self.templates.clone(),
            rowless,
            outside: RefCell::default(),
        }
    }

    pub(crate) fn outside(&self) -> BTreeSet<String> {
        self.outside.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_ids_are_replaced() {
        let (old, new) = ("a".repeat(32), "b".repeat(32));
        let mut names = Names::default();
        names.set(&old, &new);
        assert_eq!(
            names.within(&format!("SUM({{{old}.x}}) é {old}")),
            format!("SUM({{{new}.x}}) é {new}")
        );
        let longer = format!("{old}0");
        assert_eq!(names.within(&longer), longer);
        let other = "c".repeat(32);
        assert_eq!(names.within(&other), other);
        assert_eq!(names.outside().into_iter().collect::<Vec<_>>(), [other]);
    }
}
