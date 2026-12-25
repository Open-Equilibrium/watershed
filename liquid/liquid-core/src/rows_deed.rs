use std::collections::{HashMap, HashSet};

use crate::database_query::RowQuery;
use crate::several_rows::{RowsEdit, within};
use crate::start::AskedRow;
use crate::store::Store;
use crate::{
    Actor, Applied, Assign, AutomationId, BlockId, Error, FieldId, FieldKind, FieldMove, Filter,
    Mutation, Origin, Ran, Request, RowId, TableChange, Trigger, Workspace, database,
};

const MAX_TITLES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsShown {
    pub query: RowQuery,
    pub groups: Vec<GroupsShown>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupsShown {
    pub shown: Vec<Filter>,
    pub hidden: Vec<Filter>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowsDeed {
    Edit(RowsEdit),
    Press {
        table: BlockId,
        rows: Vec<RowId>,
        field: FieldId,
    },
    Remove {
        table: BlockId,
        rows: Vec<RowId>,
    },
    Move {
        table: BlockId,
        rows: Vec<RowId>,
        to: BlockId,
        fields: Vec<(FieldId, FieldMove)>,
        apart: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentsAnswer {
    pub ask_above: usize,
    pub agreed: Option<AgentsAgreed>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentsAgreed {
    pub rows: Vec<RowId>,
    pub confirmed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentsAsked {
    pub rows: Vec<RowId>,
    pub by: Vec<AskedBy>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskedBy {
    pub automation: AutomationId,
    pub name: String,
    pub to: Assign,
    pub rows: usize,
    pub titles: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowsDone {
    pub applied: Option<Applied>,
    pub ran: Vec<Ran>,
    pub left_out: usize,
    pub asked: Option<AgentsAsked>,
}

impl RowsDeed {
    fn table(&self) -> &BlockId {
        match self {
            Self::Edit(RowsEdit { table, .. })
            | Self::Press { table, .. }
            | Self::Remove { table, .. }
            | Self::Move { table, .. } => table,
        }
    }

    fn rows(&mut self) -> Vec<&mut Vec<RowId>> {
        match self {
            Self::Edit(edit) => edit.rows.iter_mut().map(|(rows, _)| rows).collect(),
            Self::Press { rows, .. } | Self::Remove { rows, .. } | Self::Move { rows, .. } => {
                vec![rows]
            }
        }
    }

    fn asks(&self) -> bool {
        matches!(self, Self::Edit(_) | Self::Press { .. })
    }
}

impl<S: Store> Workspace<S> {
    pub fn rows_in_view(
        &mut self,
        table: &BlockId,
        shown: &RowsShown,
    ) -> Result<Vec<RowId>, Error> {
        let mut rows = self.row_ids(table, &shown.query)?;
        for groups in &shown.groups {
            let hidden = self.rows_within(table, &shown.query, &groups.hidden)?;
            if hidden.is_empty() {
                continue;
            }
            let stay = self.rows_within(table, &shown.query, &groups.shown)?;
            rows.retain(|row| !hidden.contains(row) || stay.contains(row));
        }
        Ok(rows)
    }

    fn rows_within(
        &mut self,
        table: &BlockId,
        query: &RowQuery,
        groups: &[Filter],
    ) -> Result<HashSet<RowId>, Error> {
        let mut found = HashSet::new();
        for group in groups {
            let mut query = query.clone();
            query.within.push(group.clone());
            found.extend(self.row_ids(table, &query)?);
        }
        Ok(found)
    }

    pub fn change_together(
        &mut self,
        actor: &Actor,
        origin: Origin,
        mut deed: RowsDeed,
        shown: &RowsShown,
        agents: &AgentsAnswer,
    ) -> Result<RowsDone, Error> {
        self.permit(actor)?;
        let named = deed.rows().iter().map(|rows| rows.len()).sum();
        within(named)?;
        let shown: HashSet<RowId> = self
            .rows_in_view(deed.table(), shown)?
            .into_iter()
            .collect();
        for rows in deed.rows() {
            rows.retain(|row| shown.contains(row));
        }
        let picked: Vec<RowId> = deed
            .rows()
            .into_iter()
            .flatten()
            .map(|row| row.clone())
            .collect();
        let left_out = named - picked.len();
        if picked.is_empty() && left_out > 0 {
            return Ok(RowsDone {
                left_out,
                ..RowsDone::default()
            });
        }
        if !deed.asks() {
            let applied = Some(self.apply_rows(actor.clone(), origin, deed)?);
            return Ok(RowsDone {
                applied,
                left_out,
                ..RowsDone::default()
            });
        }
        self.trying(|w| {
            let before: HashSet<String> = w.asked_rows()?.into_iter().map(|one| one.id).collect();
            let table = deed.table().clone();
            let mut done = RowsDone {
                left_out,
                ..RowsDone::default()
            };
            match deed {
                RowsDeed::Press { table, rows, field } => {
                    done.ran = w.press_rows(&table, &rows, &field)?;
                }
                deed => {
                    done.applied = match w.apply_rows(actor.clone(), origin, deed) {
                        Err(Error::NoChange) => None,
                        applied => Some(applied?),
                    }
                }
            }
            let mut fresh = w.asked_rows()?;
            fresh.retain(|one| !before.contains(&one.id));
            let places: HashMap<&RowId, usize> = picked.iter().zip(0..).collect();
            fresh.sort_by_key(|one| places.get(&one.row).copied().unwrap_or(usize::MAX));
            let asked = match &agents.agreed {
                None => fresh.iter().filter(|one| !one.outside).count() > agents.ask_above,
                Some(agreed) => w.settle_agreed(&fresh, agreed)?,
            };
            if !asked {
                return Ok((done, true));
            }
            let asked = Some(w.agents_asked(&table, fresh)?);
            Ok((
                RowsDone {
                    left_out,
                    asked,
                    ..RowsDone::default()
                },
                false,
            ))
        })
    }

    fn apply_rows(
        &mut self,
        actor: Actor,
        origin: Origin,
        deed: RowsDeed,
    ) -> Result<Applied, Error> {
        match deed {
            RowsDeed::Edit(edit) => self.edit_rows(actor, origin, &edit),
            RowsDeed::Press { .. } => Err(Error::WrongKind),
            RowsDeed::Remove { table, rows } => {
                let change = TableChange {
                    removed: rows,
                    ..TableChange::of(table)
                };
                self.change_tables(actor, origin, vec![change])
            }
            RowsDeed::Move {
                table: from,
                rows,
                to,
                fields,
                apart,
            } => self.apply(Request {
                actor,
                origin,
                mutation: Mutation::MoveRows {
                    from,
                    rows,
                    to,
                    fields,
                    apart,
                },
            }),
        }
    }

    pub(crate) fn press_rows(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
        field: &FieldId,
    ) -> Result<Vec<Ran>, Error> {
        if database::field_kind(self.table_doc(table)?, table, field)? != FieldKind::Button {
            return Err(Error::NotFound);
        }
        for row in rows {
            let (_, index) = self.database_index(table)?;
            index.cells(row).ok_or(Error::NotFound)?;
            self.refuse_withheld(table, row)?;
        }
        let pressed = Trigger::Clicked(table.clone(), field.clone());
        Ok(self.run_pressed(&pressed, rows))
    }

    fn settle_agreed(&mut self, fresh: &[AskedRow], agreed: &AgentsAgreed) -> Result<bool, Error> {
        let all = agreed.confirmed >= agreed.rows.len();
        let known = agreed.rows.iter().take(agreed.confirmed);
        let known: HashSet<&RowId> = known.collect();
        let (mut confirmed, mut declined) = (Vec::new(), Vec::new());
        for one in fresh {
            if known.contains(&one.row) && !one.outside {
                confirmed.push(one.id.clone());
            } else if !all {
                declined.push(one.id.clone());
            } else if !one.outside {
                return Ok(true);
            }
        }
        self.confirm_starts(&confirmed, &declined)?;
        Ok(false)
    }

    fn agents_asked(
        &mut self,
        table: &BlockId,
        fresh: Vec<AskedRow>,
    ) -> Result<AgentsAsked, Error> {
        let (mut rows, mut by) = (Vec::new(), Vec::<AskedBy>::new());
        for one in fresh.into_iter().filter(|one| !one.outside) {
            let known = by
                .iter()
                .position(|known| known.automation == one.automation);
            let at = known.unwrap_or(by.len());
            if known.is_none() {
                by.push(AskedBy {
                    automation: one.automation,
                    name: one.name,
                    to: one.to,
                    rows: 0,
                    titles: Vec::new(),
                });
            }
            by[at].rows += 1;
            if by[at].titles.len() < MAX_TITLES {
                let title = self.row_title(table, &one.row)?;
                by[at].titles.push(title);
            }
            rows.push(one.row);
        }
        Ok(AgentsAsked { rows, by })
    }
}
