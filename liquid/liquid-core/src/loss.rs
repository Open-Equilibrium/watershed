use std::collections::{HashMap, HashSet};
use std::io;

use sha2::{Digest, Sha256};

use crate::dry_run::Made;
use crate::store::Store;
use crate::values;
use crate::{
    BlockId, Cell, Error, Field, FieldChange, FieldId, FieldKind, Mutation, NewOption, OptionId,
    Proposal, Row, RowId, SelectOption, TableChange, Workspace, database,
};

const SHOWN: usize = 5;
const UNNAMED: &str = "Untitled";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub title: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldLoss {
    pub table: BlockId,
    pub name: String,
    pub kind: Option<FieldKind>,
    pub links: bool,
    pub rows: usize,
    pub shown: Vec<Lost>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub fields: Vec<FieldLoss>,
    pub mark: String,
}

#[derive(serde::Serialize)]
pub(crate) struct Altered {
    pub(crate) row: RowId,
    pub(crate) held: Vec<String>,
    pub(crate) from: String,
    pub(crate) to: String,
}

struct Emptied {
    table: BlockId,
    field: FieldId,
    kind: Option<FieldKind>,
    links: bool,
    rows: Vec<Altered>,
}

#[derive(Default)]
struct Told {
    fields: Vec<FieldLoss>,
    hasher: Sha256,
}

struct Hashed<'a>(&'a mut Sha256);

impl io::Write for Hashed<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Told {
    fn loss(self) -> Option<Loss> {
        let mark = self.hasher.finalize();
        (!self.fields.is_empty()).then(|| Loss {
            fields: self.fields,
            mark: mark.iter().map(|byte| format!("{byte:02x}")).collect(),
        })
    }
}

pub(crate) fn shown(name: &str) -> &str {
    if name.is_empty() { UNNAMED } else { name }
}

pub(crate) fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    names.into_iter().map(shown).collect()
}

pub(crate) fn may_lose(mutation: &Mutation) -> bool {
    matches!(
        mutation,
        Mutation::SetFieldKind { .. }
            | Mutation::SetFieldAddress { .. }
            | Mutation::SetFieldSeveral { several: false, .. }
            | Mutation::SetFieldLink { .. }
            | Mutation::ChangeTables { .. }
    )
}

fn altered(field: &Field, row: Row, keeps_first: bool) -> Altered {
    let links = row.links.iter().filter(|(id, _)| *id == field.id);
    let links: Vec<_> = links.flat_map(|(_, rows)| rows).collect();
    let options = match row.cell(&field.id) {
        Some(Cell::Options(options)) => options.as_slice(),
        _ => &[],
    };
    let ids = links.iter().map(|link| link.id.as_str());
    let ids = ids.chain(options.iter().map(OptionId::as_str));
    let names = links.iter().map(|link| link.name.as_str());
    let names = named(names.chain(field.names_of(options)));
    let own = row.cell(&field.id).map(|cell| cell.text(field));
    let first = names.first().filter(|_| keeps_first).copied();
    Altered {
        held: ids.map(str::to_owned).collect(),
        from: match own.filter(|_| names.is_empty()) {
            Some(own) => own,
            None => values::join_names(names.iter().copied()),
        },
        to: first.unwrap_or_default().to_owned(),
        row: row.id.clone(),
    }
}

impl<S: Store> Workspace<S> {
    fn narrowed(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        keeps_rest: bool,
    ) -> Result<Vec<Altered>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = database.field(field)?;
        let kept = keeps_rest && known.kind != FieldKind::Link;
        if !known.several || !values::holds_values(known.kind) || kept {
            return Ok(Vec::new());
        }
        let crowded = self.holding(table, field, 2, (0, usize::MAX))?.shown;
        let narrowed = crowded.into_iter().map(|row| altered(known, row, true));
        Ok(narrowed.collect())
    }

    fn unlinked(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        target: Option<&BlockId>,
    ) -> Result<Vec<Altered>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = database.field(field)?;
        if known.kind != FieldKind::Link || known.link.as_ref() == target {
            return Ok(Vec::new());
        }
        let linking = self.holding(table, field, 1, (0, usize::MAX))?.shown;
        let unlinked = linking.into_iter().map(|row| altered(known, row, false));
        Ok(unlinked.collect())
    }

    fn rows_with(&mut self, table: &BlockId, field: &Field) -> Result<Vec<Row>, Error> {
        if values::holds_values(field.kind) {
            return Ok(self.holding(table, &field.id, 1, (0, usize::MAX))?.shown);
        }
        let (_, index) = self.table_index(table)?;
        let held = index.rows.iter().filter(|row| {
            let cell = row.cells.get(field.id.as_str());
            cell.is_some_and(|cell| *cell != Cell::Empty)
        });
        let shown = held.map(|row| crate::database_query::shown(&[&field.id], row));
        Ok(shown.collect())
    }

    fn emptied(
        &mut self,
        known: &Field,
        turns: &[&FieldChange],
        changes: &[&TableChange],
    ) -> Result<Option<Emptied>, Error> {
        let table = &changes[0].table;
        let mut turned = turns
            .iter()
            .filter(|it| (it.kind, it.several) != (known.kind, known.several));
        let kind = turned.next_back().map(|it| it.kind);
        let elsewhere = |it: &&FieldChange| it.link.is_some() && it.link != known.link;
        let links = known.kind == FieldKind::Link && turns.iter().any(elsewhere);
        if kind.is_none() && !links {
            return Ok(None);
        }
        let mut after = known.clone();
        let options = changes.iter().flat_map(|change| &change.options);
        after.options.extend(options.map(
            |NewOption {
                 option,
                 name,
                 color,
                 ..
             }| SelectOption {
                id: option.clone(),
                name: name.clone(),
                color: *color,
            },
        ));
        let written = changes.iter().flat_map(|change| &change.rows);
        let written = written.flat_map(|row| row.cells.iter().map(move |cell| (&row.row, cell)));
        let written: HashMap<&RowId, &Cell> = written
            .filter(|(_, (field, _))| *field == known.id)
            .map(|(row, (_, cell))| (row, cell))
            .collect();
        let target = turns.iter().rev().find_map(|it| it.link.clone());
        let mut rows = Vec::new();
        for row in self.rows_with(table, known)? {
            let mut lost = altered(known, row, false);
            lost.to = match (written.get(&lost.row), &target) {
                (Some(Cell::Links(linked)), Some(target)) => {
                    let titles = linked.iter().map(|row| self.row_title(target, row));
                    let titles = titles.collect::<Result<Vec<_>, _>>()?;
                    values::join_names(named(titles.iter().map(String::as_str)))
                }
                (Some(cell), _) => cell.text(&after),
                (None, _) => String::new(),
            };
            if lost.from != lost.to {
                rows.push(lost);
            }
        }
        Ok((!rows.is_empty()).then(|| Emptied {
            table: table.clone(),
            field: known.id.clone(),
            kind,
            links,
            rows,
        }))
    }

    fn emptied_by(&mut self, tables: &[TableChange]) -> Result<Vec<Emptied>, Error> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for change in tables {
            if !seen.insert(&change.table) {
                continue;
            }
            let changes = tables.iter().filter(|it| it.table == change.table);
            let changes: Vec<&TableChange> = changes.collect();
            let turns = || changes.iter().flat_map(|it| &it.fields);
            if turns().all(|turn| turn.added) {
                continue;
            }
            let database = self.database(&change.table)?.ok_or(Error::NotFound)?;
            for known in &database.fields {
                let turns: Vec<&FieldChange> = turns().filter(|it| it.field == known.id).collect();
                found.extend(self.emptied(known, &turns, &changes)?);
            }
        }
        Ok(found)
    }

    fn altered_by(&mut self, mutation: &Mutation) -> Result<Vec<Emptied>, Error> {
        let (table, field) = match mutation {
            Mutation::ChangeTables { tables } => return self.emptied_by(tables),
            Mutation::SetFieldKind { block, field, .. }
            | Mutation::SetFieldAddress { block, field, .. }
            | Mutation::SetFieldSeveral { block, field, .. }
            | Mutation::SetFieldLink { block, field, .. } => (block.clone(), field.clone()),
            _ => return Ok(Vec::new()),
        };
        let rows = self.altered_rows(mutation)?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![Emptied {
            table,
            field,
            kind: match mutation {
                Mutation::SetFieldKind { kind, .. } => Some(*kind),
                Mutation::SetFieldAddress { .. } => Some(FieldKind::Text),
                _ => None,
            },
            links: matches!(mutation, Mutation::SetFieldLink { .. }),
            rows,
        }])
    }

    fn altered_rows(&mut self, mutation: &Mutation) -> Result<Vec<Altered>, Error> {
        match mutation {
            Mutation::SetFieldKind {
                block,
                field,
                kind,
                several,
            } => {
                let (doc, index) = self.table_index(block)?;
                database::altered(doc, index, block, field, (*kind, *several))
            }
            Mutation::SetFieldAddress { block, field, .. } => {
                let (doc, index) = self.table_index(block)?;
                database::altered(doc, index, block, field, (FieldKind::Text, false))
            }
            Mutation::SetFieldSeveral {
                block,
                field,
                several: false,
                rest,
            } => self.narrowed(block, field, rest.is_some()),
            Mutation::SetFieldLink {
                block,
                field,
                table,
            } => self.unlinked(block, field, table.as_ref()),
            _ => Ok(Vec::new()),
        }
    }

    pub(crate) fn loses(&mut self, mutation: &Mutation) -> Result<bool, Error> {
        Ok(!self.altered_by(mutation)?.is_empty())
    }

    fn field_loss(
        &mut self,
        mutation: &Mutation,
        made: &Made,
        told: &mut Told,
    ) -> Result<(), Error> {
        let lost = match self.altered_by(mutation) {
            Err(Error::NotFound) => return Ok(()),
            lost => lost?,
        };
        if lost.is_empty() {
            return Ok(());
        }
        let made = made
            .iter()
            .map(|(proposed, row)| (row.as_str(), proposed.as_str()));
        let made: HashMap<&str, &str> = made.collect();
        let proposed = |id: &str| made.get(id).copied().unwrap_or(id).to_owned();
        let mut hasher = Hashed(&mut told.hasher);
        serde_json::to_writer(&mut hasher, mutation).map_err(|_| Error::WrongKind)?;
        for altered in lost.iter().flat_map(|field| &field.rows) {
            let held: Vec<_> = altered.held.iter().map(|id| proposed(id)).collect();
            let named = (
                proposed(altered.row.as_str()),
                held,
                &altered.from,
                &altered.to,
            );
            serde_json::to_writer(&mut hasher, &named).map_err(|_| Error::WrongKind)?;
        }
        for Emptied {
            table,
            field,
            kind,
            links,
            rows: altered,
        } in lost
        {
            let rows = altered.len();
            let mut shown = Vec::new();
            for Altered { row, from, to, .. } in altered.into_iter().take(SHOWN) {
                let title = self.row_title(&table, &row)?;
                shown.push(Lost { title, from, to });
            }
            let database = self.database(&table)?.ok_or(Error::NotFound)?;
            told.fields.push(FieldLoss {
                name: database.field(&field)?.name.clone(),
                table,
                kind,
                links,
                rows,
                shown,
            });
        }
        Ok(())
    }

    pub fn proposed_loss(&mut self, proposal: &Proposal) -> Result<Option<Loss>, Error> {
        let steps = &proposal.steps;
        let Some(last) = steps.iter().rposition(|step| may_lose(&step.mutation)) else {
            return Ok(None);
        };
        let (before, last) = (&steps[..last], &steps[last].mutation);
        let mut told = Told::default();
        if before.is_empty() {
            self.field_loss(last, &Made::new(), &mut told)?;
            return Ok(told.loss());
        }
        let ran = self.dry_run(
            before,
            &mut told,
            Self::field_loss,
            |workspace, told, staged| workspace.field_loss(last, &staged.made, told),
        );
        match ran {
            Ok(()) => Ok(told.loss()),
            Err(error @ (Error::Storage(_) | Error::Document(_) | Error::Random)) => Err(error),
            Err(_) => Ok(None),
        }
    }
}
