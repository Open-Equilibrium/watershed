use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::assign::{MAX_NAME, known, on_one_line};
use crate::automation::{Assigned, Given, Run, encode, failed};
use crate::start::{AssignedRow, ForRow, Kept, Order, StartState, interrupted, place, thread_key};
use crate::store::{KeptKind, Store, Write};
use crate::told_name::quoted;
use crate::{
    ActionId, Automation, AutomationId, BlockId, Cell, Error, Permission, Ran, RowId, Worker,
    Workspace,
};

pub const MAX_ROWS_TOGETHER: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderRow {
    pub id: String,
    pub title: String,
    pub previous: Option<Worker>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftRow {
    pub id: String,
    pub title: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherRow {
    pub table: BlockId,
    pub row: RowId,
    #[serde(skip)]
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenOut {
    pub host: String,
    pub thread: String,
    pub rows: Vec<RowId>,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedThreads {
    pub tables: Vec<BlockId>,
    pub taken_out: Vec<TakenOut>,
}

type Place = (BlockId, RowId);

type Failed = (Option<usize>, Error);

impl AssignedRow {
    pub(crate) fn places(&self) -> Vec<Place> {
        let others = self.others.iter();
        let others = others.map(|other| (other.table.clone(), other.row.clone()));
        let first = (self.table.clone(), self.row.clone());
        std::iter::once(first).chain(others).collect()
    }

    pub(crate) fn on(&self, places: Vec<Place>) -> Option<Self> {
        let mut places = places.into_iter();
        let (table, row) = places.next()?;
        let others = places.map(|(table, row)| OtherRow {
            table,
            row,
            title: String::new(),
        });
        Some(Self {
            table,
            row,
            others: others.collect(),
            ..self.clone()
        })
    }
}

impl Kept {
    pub(crate) fn goes_with(&self, other: &Self) -> bool {
        let together = |kept: &Self| kept.row().and_then(|row| row.together.clone());
        self.id == other.id
            || together(self).is_some_and(|group| together(other) == Some(group))
                && (&self.state, &self.thread, &self.link)
                    == (&other.state, &other.thread, &other.link)
    }

    fn is_unsent(&self) -> bool {
        self.thread.is_none() && matches!(self.state, StartState::Asked | StartState::Ready)
    }
}

#[derive(Default)]
pub(crate) struct Groups {
    open: std::cell::RefCell<HashMap<AutomationId, (String, String, usize)>>,
}

impl Groups {
    pub(crate) fn next(&self, id: &AutomationId, setup: &str) -> Result<String, Error> {
        let mut open = self.open.borrow_mut();
        if let Some((print, group, count)) = open.get_mut(id)
            && print == setup
            && *count < MAX_ROWS_TOGETHER
        {
            *count += 1;
            return Ok(group.clone());
        }
        let group = ActionId::new()?.to_string();
        open.insert(id.clone(), (setup.to_owned(), group.clone(), 1));
        Ok(group)
    }
}

pub(crate) fn joined(
    known: &[Kept],
    (automation, setup): (&AutomationId, &str),
    brought: Option<&ActionId>,
) -> Result<String, Error> {
    let mut groups: HashMap<&String, usize> = HashMap::new();
    let unsent = known.iter().filter(|kept| kept.is_unsent());
    for row in unsent.filter_map(Kept::row) {
        let same = row.automation == *automation && row.setup == setup;
        if let Some(group) = &row.together
            && same
            && brought.is_some()
            && row.brought() == brought
        {
            *groups.entry(group).or_default() += 1;
        }
    }
    let open = groups
        .into_iter()
        .find(|(_, rows)| *rows < MAX_ROWS_TOGETHER);
    match open {
        Some((group, _)) => Ok(group.clone()),
        None => Ok(ActionId::new()?.to_string()),
    }
}

pub(crate) fn common_run(group: &[Kept]) -> Option<ActionId> {
    let mut runs = group
        .iter()
        .map(|kept| kept.row().and_then(|row| row.run.as_ref()));
    let first = runs.next()??;
    runs.all(|run| run == Some(first)).then(|| first.clone())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn group_of(&mut self, kept: &Kept) -> Result<Vec<Kept>, Error> {
        let Some(row) = kept.row().filter(|row| row.together.is_some()) else {
            return Ok(vec![kept.clone()]);
        };
        let mut group = self.kept_starts()?;
        group.retain(|other| kept.goes_with(other));
        let order: HashMap<RowId, usize> = match known(self.table_index(&row.table))? {
            Some((_, index)) => index.row_ids().into_iter().zip(0..).collect(),
            None => HashMap::new(),
        };
        group.sort_by_key(|kept| kept.row().and_then(|row| order.get(&row.row).copied()));
        Ok(group)
    }

    pub(crate) fn gathering(&mut self, starts: &[Kept]) -> Result<Vec<bool>, Error> {
        let waits = |kept: &Kept| {
            let row = kept.row().filter(|row| row.together.is_some())?;
            let brought = row.brought().filter(|_| kept.is_unsent())?;
            Some((row.automation.clone(), row.setup.clone(), brought.clone()))
        };
        let mut open = HashSet::new();
        let tables = starts.iter().filter(|kept| waits(kept).is_some());
        let tables: HashSet<&BlockId> =
            tables.filter_map(|kept| Some(&kept.row()?.table)).collect();
        let mut approved = HashMap::new();
        for table in tables {
            for run in self.waiting_runs(&format!("{table} "))? {
                if !approved.contains_key(&run.automation) {
                    let known = self.approved(&run.automation)?;
                    approved.insert(run.automation.clone(), known);
                }
                if let Some(brought) = run.press.as_ref().or(run.cause.as_ref())
                    && let Some(Some(approved)) = approved.get(&run.automation)
                    && let Some((at, _)) = approved.automation.setup.assign_step()
                    && run.next < at
                    && self.can_go_on(&run, approved)?
                {
                    open.insert((run.automation, run.setup, brought.clone()));
                }
            }
        }
        let gathers = |kept| waits(kept).is_some_and(|key| open.contains(&key));
        Ok(starts.iter().map(gathers).collect())
    }

    pub(crate) fn title_or_last(&mut self, row: &ForRow) -> Result<String, Error> {
        match self.is_gone(&row.table, &row.row)? {
            true => Ok(row.title.clone()),
            false => {
                let title = known(self.title_for(&row.role, &row.table, &row.row))?;
                Ok(title.unwrap_or_default())
            }
        }
    }

    fn is_gone(&mut self, table: &BlockId, row: &RowId) -> Result<bool, Error> {
        let found = known(self.table_index(table))?;
        Ok(found.is_none_or(|(_, index)| index.cells(row).is_none()))
    }

    pub(crate) fn is_shared(&mut self, host: &str, thread: &str) -> Result<bool, Error> {
        let assigned = self.assigned_to(host, thread)?;
        Ok(assigned.is_some_and(|assigned| !assigned.others.is_empty()))
    }

    pub(crate) fn rows_order(&mut self, group: &[Kept], liq: Option<&str>) -> Result<Order, Error> {
        let mut order = Order::default();
        let mut told = Vec::new();
        let mut agreed = None;
        for kept in group {
            let row = kept.row().ok_or(Error::WrongKind)?;
            let mut title = self.title_or_last(row)?;
            let mut stale = self.row_stale(row)?;
            if stale.is_none() {
                let automation = self.automation(&row.automation)?;
                match self.rehearsed(&automation, row, &kept.id) {
                    Ok((named, row)) => {
                        title = named;
                        told.push(row);
                    }
                    Err(error) if interrupted(&error) => return Err(error),
                    Err(Error::Refused(reason)) => stale = Some(reason),
                    Err(_) => stale = Some("a step before it cannot run".into()),
                }
                agreed = Some((automation, row.table.clone()));
            }
            let id = kept.id.clone();
            match stale {
                Some(reason) => order.left.push(LeftRow { id, title, reason }),
                None => order.rows.push(OrderRow {
                    id,
                    title,
                    previous: self.worker_at(&row.table, &row.row)?,
                }),
            }
        }
        let first = order.rows.first();
        order.previous = first.and_then(|row| row.previous.clone());
        let title = first.map(|row| row.title.clone());
        let left = order.left.first();
        order.title = match (title, order.rows.len()) {
            (None, _) => left.map(|row| row.title.clone()).unwrap_or_default(),
            (Some(title), 1) => title,
            (Some(title), rows) if title.is_empty() => format!("{rows} rows"),
            (Some(title), rows) => format!("{title} and {} more", rows - 1),
        };
        match agreed.filter(|_| !told.is_empty()) {
            Some((automation, table)) => {
                order.message = self.assign_message(&automation, &table, &told, liq)?;
            }
            None => order.stale = left.map(|row| row.reason.clone()),
        }
        Ok(order)
    }

    pub(crate) fn settled_group(
        &mut self,
        group: &[Kept],
        run: &ActionId,
    ) -> Result<Vec<Write>, Error> {
        let mut writes = Vec::new();
        let first = group.first().ok_or(Error::NotFound)?;
        let mut places = Vec::new();
        for kept in group {
            writes.extend(kept.settled(&kept.worker()?)?);
            places.extend(place_of(kept));
        }
        let Some(row) = first.row() else {
            return Ok(writes);
        };
        for mut other in self.kept_starts()? {
            if group.iter().any(|kept| kept.id == other.id) {
                continue;
            }
            let left = row.together.is_some()
                && other.thread == first.thread
                && (other.row()).is_some_and(|other| other.together == row.together);
            if left && other.state == StartState::Canceled {
                places.extend(place_of(&other));
                writes.push(other.removal());
                continue;
            }
            let goes_on = other.goes_on(row, run);
            if left {
                (other.thread, other.link, other.calls) = (None, None, false);
            }
            if left || goes_on {
                writes.push(other.write()?);
            }
        }
        let assigned = AssignedRow {
            table: row.table.clone(),
            row: row.row.clone(),
            automation: row.name.chars().take(MAX_NAME).collect(),
            at: crate::clock::now_ms() / 1000,
            title: String::new(),
            others: Vec::new(),
        };
        let worker = first.worker()?;
        writes.push(Write::Remember {
            key: thread_key(&worker.host, &worker.thread),
            value: assigned
                .on(places)
                .map(|assigned| encode(&assigned))
                .transpose()?,
        });
        Ok(writes)
    }

    pub(crate) fn run_together(
        &mut self,
        automation: &Automation,
        group: &[Kept],
        assigned: &Assigned,
        settled: &[Write],
    ) -> Ran {
        let mut without: HashMap<usize, Error> = HashMap::new();
        loop {
            self.pending = settled.to_vec();
            match self.run_rows(automation, group, assigned, &without) {
                Ok(ran) => return ran,
                Err((Some(at), error))
                    if !interrupted(&error) && without.len() + 1 < group.len() =>
                {
                    self.rollback();
                    without.insert(at, error);
                }
                Err((_, error)) => {
                    self.rollback();
                    return failed(automation, error);
                }
            }
        }
    }

    fn run_rows(
        &mut self,
        automation: &Automation,
        group: &[Kept],
        assigned: &Assigned,
        without: &HashMap<usize, Error>,
    ) -> Result<Ran, Failed> {
        let whole = |error| (None, error);
        let rows: Vec<&ForRow> = group.iter().filter_map(Kept::row).collect();
        let first_row = *rows.first().ok_or((None, Error::NotFound))?;
        let table = first_row.table.clone();
        self.permitted(automation, &table).map_err(whole)?;
        let mut each = Vec::with_capacity(group.len());
        for kept in group {
            each.push(Assigned {
                id: assigned.id.clone(),
                grant: assigned.grant.clone(),
                over: assigned.over.clone(),
                pairing: assigned.pairing.clone(),
                worker: kept.worker().map_err(whole)?,
            });
        }
        let id = assigned.id.clone();
        let run_id = common_run(group);
        let first = run_id.unwrap_or_else(|| id.clone());
        let given = Given::Worker(&each[0]);
        let mut run = Run::new(
            automation,
            table.clone(),
            &first_row.row,
            given,
            &first_row.course(),
        );
        run.last.threads += 1;
        let mut told = Vec::new();
        for (at, ((kept, row), assigned)) in group.iter().zip(&rows).zip(&each).enumerate() {
            let here = |error| (Some(at), error);
            if let Some(error) = without.get(&at) {
                let title = quoted(&self.title_or_last(row).map_err(here)?);
                if self.is_gone(&table, &row.row).map_err(here)? {
                    told.push(format!("{title} was deleted and left out"));
                    continue;
                }
                if self.write_worker(kept).map_err(here)? {
                    run.touch(&table);
                    run.last.assigned += 1;
                }
                let reason = match error {
                    Error::Refused(reason) => reason.as_str(),
                    _ => "a step could not run",
                };
                told.push(format!(
                    "{title} is assigned, but nothing else ran on it: {reason}"
                ));
                continue;
            }
            self.refuse_withheld(&table, &row.row).map_err(here)?;
            run.go_to(&row.row, Given::Worker(assigned), &row.open);
            let part = row.from..automation.setup.steps.len();
            let halt = self.take_steps(&mut run, part).map_err(here)?;
            let first = row.run.clone().unwrap_or_else(|| first.clone());
            self.hold_run(&mut run, row.course(), halt, &first)
                .map_err(here)?;
        }
        run.settle_changed();
        let part = (id, first, first_row.cause.clone());
        let (action, mut notices, changed) = self.finish_run(run, part).map_err(whole)?;
        notices.extend(told);
        Ok(Ran {
            automation: automation.id.clone(),
            name: automation.setup.name.clone(),
            notices,
            changed,
            outcome: Ok(Some(action)),
        })
    }

    pub fn row_of_thread(
        &mut self,
        host: &str,
        thread: &str,
    ) -> Result<Option<AssignedRow>, Error> {
        let Some(stored) = self.assigned_to(host, thread)? else {
            return Ok(None);
        };
        let mut found = Vec::new();
        for (table, row) in stored.places() {
            let (table, row) = self.living(&table, &row)?;
            let title = known(self.shown_title(&Permission::Owner, &table, &row))?;
            found.extend(title.map(|title| OtherRow {
                title: on_one_line(&title, MAX_NAME),
                table,
                row,
            }));
        }
        let mut found = found.into_iter();
        Ok(found.next().map(|first| AssignedRow {
            table: first.table,
            row: first.row,
            title: first.title,
            others: found.collect(),
            ..stored
        }))
    }

    fn assigned_to(&mut self, host: &str, thread: &str) -> Result<Option<AssignedRow>, Error> {
        let stored = self.remembered(&thread_key(host, thread))?;
        Ok(stored.and_then(|stored| serde_json::from_str(&stored).ok()))
    }

    pub fn shared_threads(&mut self, threads: &[(String, String)]) -> Result<SharedThreads, Error> {
        let mut found = SharedThreads::default();
        for (host, thread) in threads {
            let assigned = self.assigned_to(host, thread)?;
            let Some(assigned) = assigned.filter(|assigned| !assigned.others.is_empty()) else {
                continue;
            };
            let places = assigned.places();
            let all = places.len();
            let mut rows = Vec::new();
            for (table, row) in places {
                let (at, now) = self.living(&table, &row)?;
                let worker = self.worker_in_cell(&at, &now)?;
                let held = |worker: Worker| worker.host == *host && worker.thread == *thread;
                if !worker.is_some_and(held) {
                    rows.push(row);
                }
                if !found.tables.contains(&at) {
                    found.tables.push(at);
                }
            }
            if rows.is_empty() || rows.len() == all {
                continue;
            }
            let named: Vec<&str> = rows.iter().map(RowId::as_str).collect();
            let message = match named[..] {
                [row] => format!("The person took out row {row}; leave it as it is."),
                _ => format!(
                    "The person took out rows {}; leave them as they are.",
                    named.join(", ")
                ),
            };
            found.taken_out.push(TakenOut {
                host: host.clone(),
                thread: thread.clone(),
                rows,
                message,
            });
        }
        Ok(found)
    }

    pub fn forget_taken_out(
        &mut self,
        host: &str,
        thread: &str,
        rows: &[RowId],
    ) -> Result<(), Error> {
        let Some(assigned) = self.assigned_to(host, thread)? else {
            return Ok(());
        };
        let (out, left): (Vec<Place>, Vec<Place>) =
            (assigned.places().into_iter()).partition(|(_, row)| rows.contains(row));
        let mut writes = Vec::new();
        for (table, row) in out {
            let (table, row) = self.living(&table, &row)?;
            for (table, row) in self.places_of(&table, &row)? {
                let id = place(&table, &row);
                let worker = self.store.kept(KeptKind::Assigned, &id)?;
                let worker = worker.and_then(|it| serde_json::from_str::<Worker>(&it).ok());
                if worker.is_some_and(|it| it.host == host && it.thread == thread) {
                    writes.push(Write::Keep {
                        kind: KeptKind::Assigned,
                        id,
                        value: None,
                    });
                }
            }
        }
        writes.push(Write::Remember {
            key: thread_key(host, thread),
            value: assigned.on(left).map(|left| encode(&left)).transpose()?,
        });
        self.store.migrate(&writes)
    }

    pub(crate) fn count_shared(
        &mut self,
        table: &BlockId,
        rows: &mut [crate::Row],
    ) -> Result<(), Error> {
        let cells = rows.iter_mut().flat_map(|row| &mut row.cells);
        let mut workers = cells
            .filter_map(|(_, cell)| match cell {
                Cell::Agent(worker) if worker.shared => Some(worker),
                _ => None,
            })
            .peekable();
        if workers.peek().is_none() {
            return Ok(());
        }
        let mut found: HashMap<(&str, &str), usize> = HashMap::new();
        for row in &self.table_index(table)?.1.rows {
            let on = row.cells.values().find_map(|cell| match cell {
                Cell::Agent(worker) => Some((worker.host.as_str(), worker.thread.as_str())),
                _ => None,
            });
            if let Some(on) = on {
                *found.entry(on).or_default() += 1;
            }
        }
        for worker in workers {
            let on = (worker.host.as_str(), worker.thread.as_str());
            worker.rows = found.get(&on).copied().unwrap_or_default();
        }
        Ok(())
    }
}

fn place_of(kept: &Kept) -> Option<Place> {
    let row = kept.row()?;
    Some((row.table.clone(), row.row.clone()))
}
