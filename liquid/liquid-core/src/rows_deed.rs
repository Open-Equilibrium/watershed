use std::collections::{HashMap, HashSet};

use crate::assign::digest;
use crate::database_query::RowQuery;
use crate::several_rows::{RowsEdit, within};
use crate::start::AskedRow;
use crate::store::Store;
use crate::{
    Actor, Applied, Assign, AutomationId, BlockId, Created, Error, FieldId, FieldKind, FieldMove,
    Filter, Mutation, Origin, Ran, Request, RowId, TableChange, Trigger, Workspace, database,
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
        named: Vec<String>,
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
pub struct NamedStart {
    pub automation: AutomationId,
    pub setup: String,
    pub row: RowId,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentsAgreed {
    pub starts: Vec<NamedStart>,
    pub confirmed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentsAsked {
    pub starts: Vec<NamedStart>,
    pub by: Vec<AskedBy>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskedBy {
    pub automation: AutomationId,
    pub name: String,
    pub to: Assign,
    pub rows: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowsDone {
    pub applied: Option<Applied>,
    pub ran: Vec<Ran>,
    pub ran_on: usize,
    pub left_out: usize,
    pub asked: Option<AgentsAsked>,
}

impl RowsDeed {
    pub fn size(&self) -> usize {
        match self {
            Self::Edit(edit) => edit.rows.iter().map(|(rows, _)| rows.len()).sum(),
            Self::Press { rows, .. } | Self::Remove { rows, .. } | Self::Move { rows, .. } => {
                rows.len()
            }
        }
    }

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
        deed: RowsDeed,
        shown: &RowsShown,
        agents: &AgentsAnswer,
    ) -> Result<RowsDone, Error> {
        self.on_one_day(|w| w.change_now(actor, origin, deed, shown, agents))
    }

    fn change_now(
        &mut self,
        actor: &Actor,
        origin: Origin,
        mut deed: RowsDeed,
        shown: &RowsShown,
        agents: &AgentsAnswer,
    ) -> Result<RowsDone, Error> {
        self.permit(actor)?;
        let named = deed.size();
        within(named)?;
        let unit = shown.query.unit;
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
        self.trying(|w| {
            let before: HashSet<String> = w.asked_rows()?.into_iter().map(|one| one.id).collect();
            let mut done = RowsDone {
                left_out,
                ..RowsDone::default()
            };
            let mut reached = HashMap::new();
            match deed {
                RowsDeed::Press { table, rows, field } => {
                    (done.ran, reached) = w.press_rows(&table, &rows, &field)?;
                }
                deed => {
                    done.applied = match w.apply_rows(actor.clone(), origin, deed, unit) {
                        Err(Error::NoChange) => None,
                        applied => Some(applied?),
                    }
                }
            }
            let mut fresh = w.asked_rows()?;
            fresh.retain(|one| !before.contains(&one.id));
            w.name_starts(&mut fresh, &picked, done.applied.as_ref())?;
            let asked = match &agents.agreed {
                None => fresh.iter().filter(|one| !one.outside).count() > agents.ask_above,
                Some(agreed) => w.settle_agreed(&fresh, agreed)?,
            };
            if !asked {
                let kept: HashSet<String> = w.kept_starts()?.into_iter().map(|it| it.id).collect();
                for one in fresh.iter().filter(|one| !kept.contains(&one.id)) {
                    if reached.get(&one.row) == Some(&false) {
                        reached.remove(&one.row);
                    }
                }
                done.ran_on = reached.len();
                return Ok((done, true));
            }
            let asked = Some(w.agents_asked(fresh)?);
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
        unit: crate::GroupUnit,
    ) -> Result<Applied, Error> {
        match deed {
            RowsDeed::Edit(edit) => self.edit_rows(actor, origin, &edit, unit),
            RowsDeed::Press { .. } => Err(Error::WrongKind),
            RowsDeed::Remove { table, rows, named } => {
                let change = TableChange {
                    removed: rows,
                    ..TableChange::of(table)
                };
                let request = Request {
                    actor,
                    origin,
                    mutation: Mutation::ChangeTables {
                        tables: vec![change],
                    },
                };
                self.apply_named(request, &named)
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
    ) -> Result<(Vec<Ran>, HashMap<RowId, bool>), Error> {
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

    fn name_starts(
        &mut self,
        fresh: &mut [AskedRow],
        picked: &[RowId],
        applied: Option<&Applied>,
    ) -> Result<(), Error> {
        let made = match applied.and_then(|applied| applied.created.as_ref()) {
            Some(Created::Rows(made)) => made.as_slice(),
            _ => picked,
        };
        let places: HashMap<&RowId, usize> = made.iter().zip(0..).collect();
        let place = |one: &AskedRow| places.get(&one.row).copied().unwrap_or(usize::MAX);
        fresh.sort_by_key(place);
        let mut links: HashMap<AutomationId, String> = HashMap::new();
        for one in fresh {
            if let Some(row) = picked.get(place(one)) {
                one.named.row = row.clone();
            }
            let automation = &one.named.automation;
            if !links.contains_key(automation) {
                links.insert(automation.clone(), self.link_now(automation)?);
            }
            one.named.setup = digest(&format!("{} {}", one.named.setup, links[automation]));
        }
        Ok(())
    }

    fn settle_agreed(&mut self, fresh: &[AskedRow], agreed: &AgentsAgreed) -> Result<bool, Error> {
        let known = |named: &NamedStart| {
            (
                named.automation.clone(),
                named.setup.clone(),
                named.row.clone(),
            )
        };
        let places: HashMap<_, _> = agreed.starts.iter().map(known).zip(0..).collect();
        let (mut confirmed, mut declined) = (Vec::new(), Vec::new());
        for one in fresh {
            let place = places.get(&known(&one.named));
            if agreed.confirmed > 0
                && !one.outside
                && let Some(shown) = place.and_then(|at| agreed.starts[*at].title.as_ref())
                && *shown != self.row_title(&one.table, &one.row)?
            {
                return Ok(true);
            }
            match place {
                _ if agreed.confirmed == 0 => declined.push(one.id.clone()),
                _ if one.outside => {}
                None => return Ok(true),
                Some(place) if *place < agreed.confirmed => confirmed.push(one.id.clone()),
                Some(_) => declined.push(one.id.clone()),
            }
        }
        self.confirm_starts(&confirmed, &declined)?;
        Ok(false)
    }

    fn agents_asked(&mut self, fresh: Vec<AskedRow>) -> Result<AgentsAsked, Error> {
        let (mut starts, mut by) = (Vec::new(), Vec::<AskedBy>::new());
        for mut one in fresh.into_iter().filter(|one| !one.outside) {
            let known = by
                .iter()
                .position(|known| known.automation == one.named.automation);
            let at = known.unwrap_or(by.len());
            if known.is_none() {
                by.push(AskedBy {
                    automation: one.named.automation.clone(),
                    name: one.name,
                    to: one.to,
                    rows: 0,
                });
            }
            by[at].rows += 1;
            if by[at].rows <= MAX_TITLES {
                one.named.title = Some(self.row_title(&one.table, &one.row)?);
            }
            starts.push(one.named);
        }
        Ok(AgentsAsked { starts, by })
    }
}
