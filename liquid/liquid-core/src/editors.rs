use crate::database::{CELLS, ROWS};
use crate::revision_changes::{Reading, written_by};
use crate::{
    Action, Actor, BlockId, Cell, Document, Error, Field, FieldKind, Mutation, Operation,
    Permission, RowId, Store, Workspace, told_name::ToldName,
};
use automerge::ReadDoc;
use automerge::transaction::Transactable;
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
enum By {
    You,
    Import,
    Agent(crate::AgentProfileId),
    Automation(crate::AutomationId),
    App(BlockId),
}
type Credit = (i64, By);
#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Credits {
    first: Option<Credit>,
    last: Option<Credit>,
}
struct Edits {
    rows: HashMap<RowId, Credits>,
    latest: Option<crate::ActionId>,
    incremental: bool,
}
pub(crate) struct EditHead {
    fields: Vec<crate::FieldId>,
    stamp: (u64, u64),
    latest: Option<crate::ActionId>,
    zone: String,
    reader: Option<Permission>,
    rows: HashMap<RowId, Credits>,
    names: HashMap<By, String>,
    unshown: Vec<RowId>,
}
impl EditHead {
    pub(crate) fn reread(mut self, rows: &[RowId]) -> Option<Self> {
        self.unshown.extend_from_slice(rows);
        rows.iter()
            .all(|row| self.rows.contains_key(row))
            .then_some(self)
    }
    pub(crate) fn authors(&self, row: &RowId) -> [Option<&'static str>; 2] {
        let Some(edits) = self.rows.get(row) else {
            return [None; 2];
        };
        [&edits.first, &edits.last].map(|credit| {
            Some(match &credit.as_ref()?.1 {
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
    pub(crate) fn show_edits(&mut self, table: &BlockId, fields: &[Field]) -> Result<(), Error> {
        let fields: Vec<_> = fields.iter().filter(|f| f.kind.from_history()).collect();
        if fields.is_empty() {
            return Ok(());
        }
        let ids: Vec<_> = fields.iter().map(|f| f.id.clone()).collect();
        let stamp = self.changes;
        let reader = self.reader.clone();
        let zone = crate::device_zone();
        let (doc, index) = self.database_index(table)?;
        let pending = doc.pending_ops();
        let old = index
            .edits
            .as_ref()
            .filter(|e| e.fields == ids && e.zone == zone);
        if old.is_some_and(|e| e.reader == reader && e.stamp == (stamp, index.stamp)) {
            return Ok(());
        }
        let stop = old.and_then(|e| e.latest.clone());
        let Edits {
            mut rows,
            latest,
            incremental,
        } = self.edits_since(table, stop)?;
        let (doc, index) = self.database_index(table)?;
        debug_assert_eq!(doc.pending_ops(), pending);
        let previous = index.edits.take().filter(|_| incremental);
        let mut all = HashMap::new();
        let mut names = HashMap::new();
        if let Some(old) = previous {
            all = old.rows;
            for row in old.unshown {
                rows.entry(row).or_default();
            }
            let mut renamed = false;
            for (by, prior) in old.names {
                let name = self.editor(&by);
                renamed |= prior != name;
                names.insert(by, name);
            }
            if renamed {
                for row in all.keys() {
                    rows.entry(row.clone()).or_default();
                }
            }
        } else {
            for row in &index.rows {
                rows.entry(row.id.clone()).or_default();
            }
        }
        let (_, index) = self.database_index(table)?;
        rows.retain(|row, _| all.contains_key(row) || index.positions.contains_key(row));
        let changed: Vec<_> = rows.keys().cloned().collect();
        let mut times = HashMap::new();
        for (row, update) in rows {
            let edits = all.entry(row.clone()).or_default();
            edits.first = update.first.or_else(|| edits.first.take());
            edits.last = update.last.or_else(|| edits.last.take());
            for (_, by) in [&edits.first, &edits.last].into_iter().flatten() {
                names.entry(by.clone()).or_insert_with(|| self.editor(by));
            }
        }
        let (_, index) = self.database_index(table)?;
        for row in changed {
            let edits = &all[&row];
            for field in &fields {
                let edit = match field.kind {
                    FieldKind::CreatedTime | FieldKind::CreatedBy => &edits.first,
                    _ => &edits.last,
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
            latest,
            zone,
            reader,
            rows: all,
            names,
            unshown: Vec::new(),
        });
        Ok(())
    }
    pub(crate) fn carried_edits(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
    ) -> Result<HashMap<RowId, Credits>, Error> {
        let mut out = HashMap::new();
        for row in rows {
            let (doc, index) = self.database_index(table)?;
            if let Some(credits) = index.edits.as_ref().and_then(|e| e.rows.get(row)) {
                out.insert(row.clone(), credits.clone());
                continue;
            }
            let entry = crate::database::any_row(doc, table, row).ok_or(Error::NotFound)?;
            let cells = crate::database::map(doc, &entry, CELLS)?;
            let indexed = index.at(row).ok_or(Error::NotFound)?;
            let page = indexed
                .written
                .then(|| Document::Page(indexed.page_in(table)));
            let mut credits = indexed
                .kept
                .as_ref()
                .and_then(|k| k.credits.clone())
                .unwrap_or_default();
            let mut changes = std::iter::once(entry)
                .chain(doc.map_range(&cells, ..).map(|item| item.id()))
                .filter_map(|id| doc.hash_for_opid(&id));
            let first = changes.next();
            let hashes: HashSet<_> = first.into_iter().chain(changes).collect();
            let actions: Vec<_> = hashes
                .iter()
                .filter_map(|hash| {
                    let change = ReadDoc::get_change_by_hash(&*doc, hash)?;
                    Some(
                        serde_json::from_str::<crate::history::Header>(change.message()?)
                            .ok()?
                            .action,
                    )
                })
                .collect();
            let mut history = self.store.actions(&actions)?;
            if let Some(page) = page {
                history.extend(self.store.history_of(&[page], None, 1)?);
            }
            for action in history.iter().filter(|a| a.is_edit()) {
                let edit = action.credit();
                if action.changes.iter().any(|(_, h)| Some(*h) == first) {
                    credits.first = Some(edit.clone());
                }
                if credits.last.as_ref().is_none_or(|(at, _)| *at <= action.at) {
                    credits.last = Some(edit);
                }
            }
            out.insert(row.clone(), credits);
        }
        Ok(out)
    }
    fn edits_since(
        &mut self,
        table: &BlockId,
        stop: Option<crate::ActionId>,
    ) -> Result<Edits, Error> {
        let (_, index) = self.database_index(table)?;
        let mut rows: HashMap<RowId, Credits> = HashMap::new();

        let table_doc = Document::Table(table.clone());
        let mut pages = HashMap::new();
        if stop.is_none() {
            for row in index.rows.iter().filter(|row| row.written) {
                pages.insert(Document::Page(row.page_in(table)), row.id.clone());
            }
        }
        let documents: Vec<_> = pages.keys().cloned().chain([table_doc.clone()]).collect();
        let mut reader = Reading::default();

        let mut before = None;
        let mut latest = None;
        let mut incremental = false;
        let limit = if stop.is_some() {
            8
        } else {
            documents.len() + 256
        };
        'read: loop {
            let batch = if stop.is_some() {
                self.store.history(before.as_ref(), limit)?
            } else {
                self.store.history_of(&documents, before.as_ref(), limit)?
            };
            if before.is_none() {
                latest = batch.first().map(|a| a.id.clone());
            }
            let done = batch.len() < limit;
            before = batch.last().map(|a| a.id.clone());
            for action in batch {
                if Some(&action.id) == stop.as_ref() {
                    incremental = true;
                    break 'read;
                }
                if !action.is_edit() {
                    continue;
                }
                let mut made = HashSet::new();
                let mut changed = HashSet::new();
                for (doc, hash) in &action.changes {
                    if doc != &table_doc {
                        if let Some(row) = pages.get(doc) {
                            changed.insert(row.clone());
                        } else if stop.is_some()
                            && let Document::Page(page) = doc
                            && let Some((home, row)) = self.row_of(page)?
                            && home == *table
                        {
                            changed.insert(row);
                        }
                        continue;
                    }
                    let Some(held) = self.held(doc)? else {
                        continue;
                    };
                    written_by(held, hash, &mut reader, |path, key, _| {
                        if path.get(2).map(String::as_str) != Some(ROWS) {
                            return;
                        }
                        let Some(id) = path.get(3).map(String::as_str).or(key) else {
                            return;
                        };
                        let Some(row) = RowId::parse(id) else { return };
                        if path.len() == 3 {
                            made.insert(row.clone());
                        } else if path.get(4).map(String::as_str) != Some(CELLS)
                            || key.is_some_and(crate::patch::is_mark_key)
                        {
                            return;
                        }
                        changed.insert(row);
                    });
                }
                changed.retain(|row| rows.get(row).is_none_or(|e| e.last.is_none()));
                if made.is_empty() && changed.is_empty() {
                    continue;
                }
                let edit = action.credit();
                for row in changed {
                    rows.entry(row).or_default().last = Some(edit.clone());
                }
                for row in made {
                    rows.entry(row).or_default().first = Some(edit.clone());
                }
            }
            if done {
                break;
            }
        }

        if !incremental {
            let (_, index) = self.database_index(table)?;
            for row in &index.rows {
                if let Some(kept) = row.kept.as_ref().and_then(|k| k.credits.as_ref()) {
                    let edits = rows.entry(row.id.clone()).or_default();
                    edits.first = edits.first.take().or_else(|| kept.first.clone());
                    edits.last = edits.last.take().or_else(|| kept.last.clone());
                }
            }
        }
        Ok(Edits {
            rows,
            latest,
            incremental,
        })
    }
}
