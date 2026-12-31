use crate::database;
use crate::model::{self, Entry};
use crate::workspace::Loaded;
use crate::{
    Action, Actor, BlockId, Cell, Document, Error, Field, FieldKind, Mutation, Operation,
    Permission, RowId, Store, Workspace, told_name::ToldName,
};
use automerge::{AutoCommit, ObjId, ReadDoc, transaction::Transactable};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) const MADE: &str = "row-made";
pub(crate) const EDITED: &str = "row-edited";

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
enum By {
    You,
    Import,
    Agent(crate::AgentProfileId),
    Automation(crate::AutomationId),
    App(BlockId),
}
type Credit = (i64, By);
#[derive(Default, Clone)]
pub(crate) struct Credits {
    first: Option<Credit>,
    last: Option<Credit>,
}
impl Credits {
    pub(crate) fn read((doc, rows): (&AutoCommit, &ObjId), row: &Entry) -> Self {
        let credit = |stored: &str| serde_json::from_str::<Credit>(stored).ok();
        let one = |key| row.get(key).and_then(credit);
        let newest = || {
            let entry = model::child(doc, rows, &row.id)?;
            let held = doc.get_all(entry, EDITED).ok()?.into_iter();
            held.filter_map(|(held, _)| credit(held.as_str()?))
                .max_by_key(|(at, _)| *at)
        };
        Self {
            first: one(MADE),
            last: row.merged.then(newest).flatten().or_else(|| one(EDITED)),
        }
    }

    fn last(&self) -> Option<&Credit> {
        self.last.as_ref().or(self.first.as_ref())
    }

    pub(crate) fn write(&self, doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
        for (key, credit) in [(MADE, &self.first), (EDITED, &self.last)] {
            match credit {
                Some(credit) => put(doc, entry, key, credit)?,
                None => crate::database::drop_key(doc, entry, key)?,
            }
        }
        Ok(())
    }
}

fn put(doc: &mut AutoCommit, entry: &ObjId, key: &str, credit: &Credit) -> Result<(), Error> {
    let stored = serde_json::to_string(credit).map_err(|_| Error::WrongKind)?;
    Ok(doc.put(entry, key, stored)?)
}

fn minute((at, _): &Credit) -> i64 {
    at.div_euclid(60_000)
}

pub(crate) struct EditHead {
    fields: Vec<crate::FieldId>,
    stamp: (u64, u64),
    reader: Option<Permission>,
    zone: String,
    names: HashMap<By, String>,
    unshown: HashSet<RowId>,
}
impl EditHead {
    pub(crate) fn reread(&mut self, rows: &[RowId]) {
        self.unshown.extend(rows.iter().cloned());
    }
}
impl crate::database::Indexed {
    pub(crate) fn authors(&self) -> [Option<&'static str>; 2] {
        let credits = &self.credits;
        [credits.first.as_ref(), credits.last()].map(|credit| {
            Some(match &credit?.1 {
                By::Import => "import",
                By::App(_) => "app",
                By::Automation(_) => "automation",
                By::Agent(_) => "agent",
                By::You => return None,
            })
        })
    }
}
impl Action {
    pub(crate) fn is_edit(&self) -> bool {
        !matches!(
            &self.operation,
            Operation::Purged { .. }
                | Operation::Mutation(
                    Mutation::RemoveOption { .. }
                        | Mutation::MoveRows { .. }
                        | Mutation::MoveRow {
                            group: None,
                            sub: None,
                            ..
                        }
                        | Mutation::MoveViewRow {
                            group: None,
                            sub: None,
                            ..
                        }
                )
        ) && !matches!(&self.operation,Operation::Mutation(Mutation::SetRows{sets,..}) if sets.is_empty())
    }
    fn credit(&self) -> Credit {
        let by = match &self.actor {
            Actor::Person(_)
                if matches!(
                    self.operation,
                    Operation::Mutation(Mutation::ImportTables { .. })
                ) =>
            {
                By::Import
            }
            Actor::Person(_) => By::You,
            Actor::Agent { profile, .. } => By::Agent(profile.clone()),
            Actor::Automation(id) => By::Automation(id.clone()),
            Actor::App { app, .. } => By::App(app.clone()),
        };
        (self.at, by)
    }
}
impl FieldKind {
    pub fn value_kind(self) -> Self {
        match self {
            Self::CreatedBy | Self::EditedBy => Self::Text,
            Self::CreatedTime | Self::EditedTime => Self::Date,
            other => other,
        }
    }

    pub fn from_history(self) -> bool {
        self.value_kind() != self
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn reading_as<T>(
        &mut self,
        reader: &Permission,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let was = self.reader.replace(reader.clone());
        let answer = run(self);
        self.reader = was;
        answer
    }

    fn editor(&mut self, by: &By) -> String {
        let mut told = |name: ToldName| {
            let Some(reader) = self.reader.clone() else {
                return name.unnamed();
            };
            self.name_for(&reader, &name, &HashMap::new(), &mut Default::default())
                .trim_matches(['“', '”'])
                .to_owned()
        };
        match by {
            By::Import => "Import".into(),
            By::You => "You".into(),
            By::Automation(id) => told(ToldName::Automation(id.clone())),
            By::App(id) => told(ToldName::App(id.clone())),
            By::Agent(id) if id.as_str() == crate::agent::LIQUID_AI => "Tide".into(),
            By::Agent(id) => self
                .known_agents()
                .ok()
                .flatten()
                .and_then(|a| a.agents.into_iter().find(|a| a.id == id.as_str()))
                .map_or_else(|| "An agent".into(), |a| a.name),
        }
    }
    pub(crate) fn edit_name(&mut self, action: &Action) -> Option<String> {
        let (_, by) = action.credit();
        matches!(by, By::App(_) | By::Import).then(|| self.editor(&by))
    }

    pub(crate) fn stamp_rows(
        &mut self,
        action: &Action,
        edited: Vec<(BlockId, RowId)>,
        touched: &[Document],
        changed: &mut Vec<crate::Changed>,
    ) -> Result<Vec<Document>, Error> {
        let mut beside = Vec::new();
        let mut rows: BTreeMap<BlockId, BTreeMap<RowId, bool>> = BTreeMap::new();
        for (table, row) in edited {
            rows.entry(table).or_default().insert(row, false);
        }
        for document in touched {
            let is_written = |loaded: &Loaded| loaded.doc.pending_ops() > 0;
            if !self.docs.get(document).is_some_and(is_written) {
                continue;
            }
            match document {
                Document::Table(table) => {
                    let is_new = self.docs[document].chunks == 0;
                    let (_, index) = self.database_index(table)?;
                    let mut pending = std::mem::take(&mut index.pending);
                    if is_new {
                        pending.extend(index.rows.iter().map(|row| (row.id.clone(), true)));
                    }
                    rows.entry(table.clone()).or_default().extend(pending);
                }
                Document::Page(page) => {
                    if let Some((table, row)) = self.row_of(page)? {
                        rows.entry(table).or_default().entry(row).or_default();
                    }
                }
                _ => {}
            }
        }
        if !action.is_edit() {
            return Ok(beside);
        }
        let credit = action.credit();
        for (table, rows) in rows {
            let (doc, index) = self.database_index(&table)?;
            let before = doc.pending_ops();
            let map = database::map(doc, &database::entry(doc, &table)?, database::ROWS)?;
            for (row, is_made) in rows {
                let Some(&at) = index.positions.get(&row) else {
                    continue;
                };
                let credits = &mut index.rows[at].credits;
                let same = |last: &Credit| last.1 == credit.1 && minute(last) == minute(&credit);
                if !is_made && credits.last().is_some_and(same) {
                    continue;
                }
                let (key, held) = match is_made {
                    true => (MADE, &mut credits.first),
                    false => (EDITED, &mut credits.last),
                };
                let entry = model::child(doc, &map, row.as_str()).ok_or(Error::NotFound)?;
                put(doc, &entry, key, &credit)?;
                *held = Some(credit.clone());
                if let Some(head) = &mut index.edits {
                    head.unshown.insert(row);
                }
            }
            if doc.pending_ops() > before {
                let document = Document::Table(table.clone());
                if !touched.contains(&document) {
                    beside.push(document);
                }
                let shown = crate::Changed::Table(table);
                if !changed.contains(&shown) {
                    changed.push(shown);
                }
            }
        }
        Ok(beside)
    }

    pub(crate) fn show_edits(&mut self, table: &BlockId, fields: &[Field]) -> Result<(), Error> {
        let fields: Vec<_> = fields.iter().filter(|f| f.kind.from_history()).collect();
        if fields.is_empty() {
            return Ok(());
        }
        let ids: Vec<_> = fields.iter().map(|f| f.id.clone()).collect();
        let stamp = self.changes;
        let reader = self.reader.clone();
        let zone = crate::device_zone();
        let (_, index) = self.database_index(table)?;
        let old = index
            .edits
            .take()
            .filter(|e| e.fields == ids && e.zone == zone);
        let mut names = HashMap::new();
        let mut changed = None;
        if let Some(old) = old {
            if old.stamp == (stamp, index.stamp) && old.unshown.is_empty() && old.reader == reader {
                index.edits = Some(old);
                return Ok(());
            }
            let mut renamed = false;
            for (by, prior) in old.names {
                let name = self.editor(&by);
                renamed |= prior != name;
                names.insert(by, name);
            }
            changed = (!renamed).then(|| old.unshown.into_iter().collect());
        }
        let (_, index) = self.database_index(table)?;
        let changed = changed.unwrap_or_else(|| index.row_ids());
        let mut times = HashMap::new();
        let changed: Vec<_> = changed
            .into_iter()
            .filter_map(|row| {
                let edits = index.at(&row)?.credits.clone();
                for (_, by) in [&edits.first, &edits.last].into_iter().flatten() {
                    names.entry(by.clone()).or_default();
                }
                Some((row, edits))
            })
            .collect();
        for (by, name) in &mut names {
            if name.is_empty() {
                *name = self.editor(by);
            }
        }
        let (_, index) = self.database_index(table)?;
        for (row, edits) in changed {
            for field in &fields {
                let edit = match field.kind {
                    FieldKind::CreatedTime | FieldKind::CreatedBy => edits.first.as_ref(),
                    _ => edits.last(),
                };
                let value = match edit {
                    Some((_, by)) if field.kind.value_kind() == FieldKind::Text => {
                        Cell::Text(names[by].clone())
                    }
                    Some((at, _)) => times
                        .entry(*at)
                        .or_insert_with(|| {
                            jiff::Timestamp::from_millisecond(*at)
                                .ok()
                                .and_then(crate::zone::local_date)
                                .map_or(Cell::Empty, Cell::Date)
                        })
                        .clone(),
                    _ => Cell::Empty,
                };
                if index.cell(&row, &field.id) != value {
                    index.set(&row, &field.id, &value);
                }
            }
        }
        index.edits = Some(EditHead {
            fields: ids,
            stamp: (stamp, index.stamp),
            zone,
            reader,
            names,
            unshown: HashSet::new(),
        });
        Ok(())
    }
}
