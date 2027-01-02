use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::transaction::Transactable;
use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Host};
use serde_json::{Value, json};

use crate::agent::{Gate, scope_of};
use crate::app::{AppBlock, AppCall, AppRuntime, Declaration, Hosted, app_error, validate_args};
use crate::automation::starts_automations;
use crate::calculation::Used;
use crate::database::Database;
use crate::database_query::{Filter, Match, RowQuery, Sort, check_filter, check_sort};
use crate::proposal::Staged;
use crate::role::Scope;
use crate::row_json::row_fields;
use crate::store::Store;
use crate::workspace::{Loaded, Recorded, Workspace, Written};
use crate::workspace_commit::Events;
use crate::zone::Moment;
use crate::{
    Action, ActionId, Actor, Allows, Applied, AreaId, BlockId, Capability, Cell, Changed, Created,
    Document, Error, Field, FieldId, FieldKind, IndexWrite, MemoryStore, Mutation, Operation,
    OptionId, Origin, PageId, Permission, Place, Row, RowId, Write,
};

pub use liquid_channel::APP_PAGE_ROWS;
pub use liquid_channel::MAX_APP_PAGE_ROWS;

#[derive(Clone, Debug, PartialEq)]
pub struct QueryRun {
    pub value: Value,
    pub reads: Vec<BlockId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionRun {
    pub value: Value,
    pub applied: Option<Applied>,
}

type Acted = (AppLease, AppWorker, Result<Value, AppError>);

impl<S: Store> Workspace<S> {
    pub fn run_query_with(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        query: &str,
        args: Value,
    ) -> Result<QueryRun, Error> {
        let mut lease = self.lease_query(page, block, call, query, args)?;
        let (worker, outcome) = self.run_lease(&mut lease)?;
        self.finish_query(lease, Some(worker), outcome)
    }

    pub fn check_app_read(
        &mut self,
        call: &AppCall,
        page: &PageId,
        block: &BlockId,
    ) -> Result<(), Error> {
        self.check_call(call)?;
        self.app_on(page, block)?;
        if self.app_readable(&call.permission, block)? {
            Ok(())
        } else {
            Err(Error::App(
                "the caller's Role does not allow reading the App".into(),
            ))
        }
    }

    pub fn lease_query(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        query: &str,
        args: Value,
    ) -> Result<AppLease, Error> {
        self.check_call(call)?;
        let app = self.app(page, block)?;
        let area = self.app_area(block)?;
        if !self.app_allows(&call.permission, &area, block, None)?.read {
            return Err(Error::App(format!(
                "the caller's Role does not allow reading the App for {query}"
            )));
        }
        self.lease(block, call, (query, args), (app, area), None)
    }

    pub fn lease_action(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        action: &str,
        args: Value,
        shown: Option<&AppBlock>,
    ) -> Result<AppLease, Error> {
        self.check_call(call)?;
        let app = self.app(page, block)?;
        if shown.is_some_and(|shown| *shown != app) {
            return Err(Error::App("the App changed before the action ran".into()));
        }
        let mut acting = Acting {
            page: page.clone(),
            allowed: false,
            read: false,
            owned: Vec::new(),
            pending: Pending::default(),
            uncommitted: Uncommitted::default(),
            used: HashSet::new(),
            failed: None,
            reader: self.reader.clone(),
            turn: self.turn.clone(),
            began: self.moment(),
            week_begins: self.week_begins(),
        };
        let area = self.using(&mut acting.used, |w| {
            let area = w.app_area(block)?;
            let allows = w.app_allows(&call.permission, &area, block, Some(action))?;
            (acting.allowed, acting.read) = (allows.apply, allows.read);
            acting.owned = w.owned_tables(block)?;
            Ok::<_, Error>(area)
        })?;
        self.lease(block, call, (action, args), (app, area), Some(acting))
    }

    fn lease(
        &mut self,
        block: &BlockId,
        call: &AppCall,
        (name, args): (&str, Value),
        (app, area): (AppBlock, AreaId),
        acting: Option<Acting>,
    ) -> Result<AppLease, Error> {
        let cached = self.app_hosts.remove(block);
        let runtime = if cached.is_none() {
            Some(self.app_runtime()?)
        } else {
            None
        };
        self.leased += 1;
        self.app_leases.insert(block.clone(), self.leased);
        Ok(AppLease {
            block: block.clone(),
            name: name.to_owned(),
            args,
            call: call.clone(),
            area,
            app,
            runtime,
            cached,
            declaration: None,
            reads: Vec::new(),
            growth: None,
            number: self.leased,
            acting,
        })
    }

    pub fn answer_app(&mut self, lease: &mut AppLease, request: &Value) -> Result<Value, AppError> {
        let declared = lease
            .declaration
            .as_ref()
            .or_else(|| lease.cached.as_ref().map(|host| &host.declaration))
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "the App call is not prepared"))?;
        let Some(acting) = &mut lease.acting else {
            let (read, owned) = self
                .app_allows(&lease.call.permission, &lease.area, &lease.block, None)
                .and_then(|allows| Ok((allows.read, self.owned_tables(&lease.block)?)))
                .map_err(|error| {
                    AppError::new(AppErrorKind::Run, refusal(self, &lease.block, error))
                })?;
            let mut access = Access {
                workspace: self,
                permission: &lease.call.permission,
                owned: &owned,
                declared,
                app: &lease.app,
                read,
                growth: lease.growth.as_mut(),
                reads: &mut lease.reads,
                pending: None,
            };
            return access.request(&lease.block, request);
        };
        if let Some(failed) = &acting.failed {
            return Err(failed.clone());
        }
        let (began, reader) = (acting.began.clone(), acting.reader.clone());
        let day = self.read_at.replace(OnceCell::from(began));
        let reader = std::mem::replace(&mut self.reader, reader);
        let answer = self.using(&mut acting.used, |workspace| {
            let mut access = Access {
                workspace,
                permission: &lease.call.permission,
                owned: &acting.owned,
                declared,
                app: &lease.app,
                read: acting.read,
                growth: lease.growth.as_mut(),
                reads: &mut lease.reads,
                pending: Some(&mut acting.pending),
            };
            access.request(&lease.block, request)
        });
        (self.read_at, self.reader) = (day, reader);
        if let Err(error) = &answer {
            acting.failed = Some(error.clone());
            acting.pending = Pending::default();
            self.rollback();
        }
        answer
    }

    fn using<T>(&mut self, used: &mut HashSet<Document>, work: impl FnOnce(&mut Self) -> T) -> T {
        let others = self.used.replace(std::mem::take(used));
        let done = work(self);
        *used = std::mem::replace(&mut self.used, others).unwrap_or_default();
        done
    }

    pub fn still_holds(&mut self, lease: &AppLease) -> bool {
        let Some(acting) = &lease.acting else {
            return true;
        };
        let (now, call) = (self.moment(), &lease.call);
        let allowed = match &call.actor {
            actor @ Actor::Agent { .. } => self.authority(actor).as_ref() == Ok(&call.permission),
            _ => true,
        };
        allowed
            && self.held.is_none()
            && self.week_begins() == acting.week_begins
            && (&now.zone, now.day()) == (&acting.began.zone, acting.began.day())
            && self.app_on(&acting.page, &lease.block).is_ok()
    }

    pub fn set_aside(&mut self, lease: &mut AppLease) {
        let Some(acting) = &mut lease.acting else {
            return;
        };
        let touched = &mut acting.pending.touched;
        touched.sort_by_key(Document::key);
        touched.dedup();
        for document in touched {
            let docs = &mut acting.uncommitted.docs;
            if !docs.contains_key(document) {
                let saved = self.docs.get(document).and_then(Loaded::saved);
                docs.insert(document.clone(), saved);
            }
        }
        self.exchange(&mut acting.uncommitted);
    }

    pub fn set_back(&mut self, lease: &mut AppLease) {
        if let Some(acting) = &mut lease.acting {
            self.exchange(&mut acting.uncommitted);
        }
    }

    fn exchange(&mut self, other: &mut Uncommitted) {
        for (document, kept) in &mut other.docs {
            let held = match kept.take() {
                Some(kept) => self.docs.insert(document.clone(), kept),
                None => self.docs.remove(document),
            };
            *kept = held;
        }
        std::mem::swap(&mut self.pending, &mut other.writes);
        std::mem::swap(&mut self.files_due, &mut other.files_due);
    }

    pub fn finish_query(
        &mut self,
        mut lease: AppLease,
        worker: Option<AppWorker>,
        outcome: Result<Value, AppError>,
    ) -> Result<QueryRun, Error> {
        self.keep_host(&mut lease, worker);
        let value = outcome.map_err(app_error)?;
        Ok(QueryRun {
            value,
            reads: lease.reads,
        })
    }

    pub fn keep_host(&mut self, lease: &mut AppLease, worker: Option<AppWorker>) {
        if self.app_leases.get(&lease.block) == Some(&lease.number)
            && let (Some(worker), Some(declaration)) = (worker, lease.declaration.take())
            && crate::app::app_live(&self.docs, &lease.block)
        {
            self.app_hosts.insert(
                lease.block.clone(),
                Hosted {
                    worker,
                    declaration,
                },
            );
        }
    }

    pub fn finish_action(
        &mut self,
        mut lease: AppLease,
        worker: Option<AppWorker>,
        outcome: Result<Value, AppError>,
        asked: bool,
    ) -> Result<ActionRun, Error> {
        self.keep_host(&mut lease, worker);
        let value = outcome
            .inspect_err(|_| self.rollback())
            .map_err(app_error)?;
        let acting = lease.acting.ok_or(Error::NotAllowed)?;
        let (call, block, action) = (&lease.call, &lease.block, &lease.name);
        let mut pending = acting.pending;
        pending.unasked = !asked;
        let reader = std::mem::replace(&mut self.reader, acting.reader);
        let turn = std::mem::replace(&mut self.turn, acting.turn);
        let applied = self.on_one_day(|w| {
            if !pending.held {
                return w.commit_app_action(call, block, action, pending, None);
            }
            w.rollback();
            let proposed = w.propose_staged(
                call.actor.clone(),
                call.origin.clone(),
                call.permission.clone(),
                pending.steps,
                Some((block.clone(), action.clone())),
            );
            proposed.map(Some)
        });
        (self.reader, self.turn) = (reader, turn);
        Ok(ActionRun {
            value,
            applied: applied?,
        })
    }

    pub fn run_action(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        action: &str,
        args: Value,
    ) -> Result<ActionRun, Error> {
        let (lease, worker, outcome) = self.act(page, block, call, action, args)?;
        self.finish_action(lease, Some(worker), outcome, true)
    }

    fn act(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        action: &str,
        args: Value,
    ) -> Result<Acted, Error> {
        let mut lease = self.lease_action(page, block, call, action, args, None)?;
        let (worker, outcome) = self.run_lease(&mut lease)?;
        Ok((lease, worker, outcome))
    }

    pub(crate) fn run_lease(
        &mut self,
        lease: &mut AppLease,
    ) -> Result<(AppWorker, Result<Value, AppError>), Error> {
        let mut worker = lease.prepare()?;
        let (export, args) = lease.export();
        let mut host = Leased {
            workspace: self,
            lease,
        };
        let outcome = worker.call_with(&export, &[args], &mut host);
        Ok((worker, outcome))
    }

    pub(crate) fn approve_run(
        &mut self,
        actor: Actor,
        approver: &Actor,
        by: &Permission,
        run: &(BlockId, String),
        steps: &[Staged],
        prelude: Written,
    ) -> Result<Applied, Error> {
        let (app, action) = run;
        let call = AppCall {
            actor,
            permission: by.clone(),
            origin: Origin::Ui,
        };
        let mut pending = Pending {
            touched: prelude.touched,
            changed: prelude.changed,
            ..Pending::default()
        };
        let mut made: Vec<(RowId, RowId)> = Vec::new();
        let replayed = steps.iter().try_for_each(|step| {
            let mut mutation = step.mutation.clone();
            for (from, to) in &made {
                renamed(&mut mutation, from, to);
            }
            let created = track(self, &mut pending, &mutation)?;
            if let (Some(from), Some(Created::Row(to))) = (&step.made, created) {
                made.push((from.clone(), to));
            }
            Ok(())
        });
        let applied = replayed.and_then(|()| {
            self.commit_app_action(&call, app, action, pending, Some(approver.clone()))?
                .ok_or(Error::NoChange)
        });
        applied.inspect_err(|_| self.rollback())
    }

    fn check_call(&self, call: &AppCall) -> Result<(), Error> {
        match (&call.permission, &call.actor) {
            (_, Actor::App { .. }) => Err(Error::NotAllowed),
            (Permission::Owner, Actor::Person(person)) if *person == *self.owner() => Ok(()),
            (Permission::Owner, _) => Err(Error::NotAllowed),
            (Permission::Role(_) | Permission::Agent { .. }, _) => Ok(()),
        }
    }

    fn commit_app_action(
        &mut self,
        call: &AppCall,
        block: &BlockId,
        action: &str,
        pending: Pending,
        approver: Option<Actor>,
    ) -> Result<Option<Applied>, Error> {
        let Pending {
            mut touched,
            mut changed,
            mut index,
            events,
            unasked,
            ..
        } = pending;
        let starts = !unasked && approver.is_none() && starts_automations(&call.actor);
        touched.sort_by_key(Document::key);
        touched.dedup();
        let unchanged = touched.iter().all(|document| {
            self.docs
                .get(document)
                .is_none_or(|loaded| loaded.doc.pending_ops() == 0)
        });
        if unchanged {
            return Ok(None);
        }
        if let Err(error) = self.refresh_shown_values(&mut touched, &mut changed, &mut index) {
            self.rollback();
            return Err(error);
        }
        touched.sort_by_key(Document::key);
        touched.dedup();
        changed.dedup();
        let fired = events.finish(self).inspect_err(|_| self.rollback())?;
        let id = ActionId::new()?;
        let record = Action {
            id: id.clone(),
            actor: Actor::App {
                app: block.clone(),
                caller: Box::new(call.actor.clone()),
            },
            origin: call.origin.clone(),
            permission: call.permission.clone(),
            operation: Operation::App {
                app: block.clone(),
                action: action.to_owned(),
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            began: None,
            approver,
            quiet: self.stays_quiet(starts, &fired),
            turn: None,
        };
        if crate::review::awaits_review(&record) {
            changed.push(crate::Changed::Reviews);
        }
        let recorded = Recorded {
            app_pressed: starts,
            ..Recorded::default()
        };
        self.record_noted(
            record,
            &touched,
            (Vec::new(), recorded),
            index,
            &mut changed,
        )?;
        self.settle_files(&mut changed);
        let ran = self.run_fired(starts, &fired, &id, &mut changed);
        Ok(Some(Applied {
            ran,
            ..Applied::new(id, changed)
        }))
    }
}

#[derive(Default)]
pub(crate) struct Growth {
    pub(crate) target: usize,
    pub(crate) originals: HashMap<(BlockId, RowId), RowId>,
}

pub struct AppLease {
    block: BlockId,
    name: String,
    args: Value,
    call: AppCall,
    area: AreaId,
    app: AppBlock,
    runtime: Option<AppRuntime>,
    cached: Option<Hosted>,
    declaration: Option<Declaration>,
    reads: Vec<BlockId>,
    pub(crate) growth: Option<Growth>,
    number: u64,
    acting: Option<Acting>,
}

struct Acting {
    page: PageId,
    allowed: bool,
    read: bool,
    owned: Vec<(BlockId, String)>,
    pending: Pending,
    uncommitted: Uncommitted,
    used: HashSet<Document>,
    failed: Option<AppError>,
    reader: Option<Permission>,
    turn: Option<crate::AgentTurn>,
    began: Moment,
    week_begins: i64,
}

#[derive(Default)]
struct Uncommitted {
    docs: HashMap<Document, Option<Loaded>>,
    writes: Vec<Write>,
    files_due: BTreeSet<(PageId, BlockId)>,
}

impl AppLease {
    pub fn reads(&self) -> &[BlockId] {
        &self.reads
    }

    pub fn uses(&self) -> Option<&HashSet<Document>> {
        self.acting.as_ref().map(|acting| &acting.used)
    }

    pub fn is_ready(&self) -> bool {
        self.cached
            .as_ref()
            .is_some_and(|hosted| hosted.runs(&self.app))
    }

    pub fn export(&mut self) -> (String, Value) {
        let kind = match self.acting {
            Some(_) => "actions",
            None => "queries",
        };
        (format!("{kind}.{}", self.name), self.args.take())
    }

    pub fn prepare(&mut self) -> Result<AppWorker, Error> {
        let hosted = Hosted::ready(
            self.cached.take(),
            || self.runtime.take().ok_or(Error::NotFound),
            &self.app,
        )?;
        let declaration = self.declaration.insert(hosted.declaration);
        let name = &self.name;
        match &self.acting {
            None if !declaration.queries.contains(name) => {
                return Err(Error::App(format!("the App has no query named {name}")));
            }
            None => {}
            Some(acting) => {
                let declared = declaration.actions.iter().find(|known| known.name == *name);
                let declared = declared
                    .ok_or_else(|| Error::App(format!("the App has no action named {name}")))?;
                if !acting.allowed {
                    return Err(Error::App(format!(
                        "the caller's Role does not allow running {name}"
                    )));
                }
                validate_args(&declared.args, &self.args)?;
            }
        }
        Ok(hosted.worker)
    }
}

impl Workspace<MemoryStore> {
    pub(crate) fn rehearse_action(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        action: &str,
        args: Value,
    ) -> Result<Value, Error> {
        let (mut lease, worker, outcome) = self.act(page, block, call, action, args)?;
        self.keep_host(&mut lease, Some(worker));
        let value = outcome
            .inspect_err(|_| self.rollback())
            .map_err(app_error)?;
        let pending = lease.acting.ok_or(Error::NotAllowed)?.pending;
        self.commit_app_action(call, block, action, pending, None)?;
        Ok(value)
    }

    pub(crate) fn rehearse_tables(
        &mut self,
        block: &BlockId,
        call: &AppCall,
        written: Written,
    ) -> Result<(), Error> {
        for (document, doc) in written.new {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
        let pending = Pending {
            touched: written.touched,
            changed: written.changed,
            ..Pending::default()
        };
        self.commit_app_action(call, block, "tables", pending, None)?;
        Ok(())
    }
}

struct Leased<'a, S: Store> {
    workspace: &'a mut Workspace<S>,
    lease: &'a mut AppLease,
}

impl<S: Store> Host for Leased<'_, S> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        self.workspace.answer_app(self.lease, request)
    }
}

#[derive(Default)]
struct Pending {
    touched: Vec<Document>,
    changed: Vec<Changed>,
    index: Vec<IndexWrite>,
    events: Events,
    steps: Vec<Staged>,
    held: bool,
    unasked: bool,
}

fn track<S: Store>(
    workspace: &mut Workspace<S>,
    pending: &mut Pending,
    mutation: &Mutation,
) -> Result<Option<Created>, Error> {
    pending.events.before(workspace, mutation)?;
    let written = workspace.write(mutation, false)?;
    if written.touched.is_empty() {
        return Ok(written.created);
    }
    let index = workspace.index_writes(mutation, &written, None)?;
    let created = written.created;
    pending.events.created(mutation, created.as_ref());
    pending.touched.extend(written.touched);
    pending.changed.extend(written.changed);
    pending.index.extend(index);
    Ok(created)
}

pub(crate) fn renamed(mutation: &mut Mutation, from: &RowId, to: &RowId) {
    let rename_row = |row: &mut RowId| {
        if row == from {
            *row = to.clone();
        }
    };
    let rename_cell = |cell: &mut Cell| {
        if let Cell::Links(rows) = cell {
            rows.iter_mut().for_each(&rename_row);
        }
    };
    match mutation {
        Mutation::SetCell { row, value, .. } => {
            rename_row(row);
            rename_cell(value);
        }
        Mutation::SetCells { row, cells, .. } => {
            rename_row(row);
            cells.iter_mut().for_each(|(_, cell)| rename_cell(cell));
        }
        Mutation::ChangeValues {
            row, cells, values, ..
        } => {
            rename_row(row);
            cells.iter_mut().for_each(|(_, cell)| rename_cell(cell));
            for change in values {
                rename_cell(&mut change.add);
                rename_cell(&mut change.remove);
            }
        }
        Mutation::AddRow { cells, .. } => {
            cells.iter_mut().for_each(|(_, cell)| rename_cell(cell));
        }
        Mutation::RemoveRow { row, .. } => rename_row(row),
        _ => {}
    }
}

struct Access<'a, S: Store> {
    workspace: &'a mut Workspace<S>,
    permission: &'a Permission,
    owned: &'a [(BlockId, String)],
    declared: &'a Declaration,
    app: &'a AppBlock,
    read: bool,
    growth: Option<&'a mut Growth>,
    reads: &'a mut Vec<BlockId>,
    pending: Option<&'a mut Pending>,
}

impl<S: Store> Access<'_, S> {
    fn resolve(&self, name: &str) -> Result<(BlockId, bool), Error> {
        if let Some((table, _)) = self.owned.iter().find(|(_, known)| known == name) {
            return Ok((table.clone(), true));
        }
        if !self.declared.connections.iter().any(|alias| alias == name) {
            return Err(Error::App(format!(
                "the App is not connected to a Table named {name}"
            )));
        }
        let table =
            self.app.connections.get(name).ok_or_else(|| {
                Error::App(format!("the connection {name} is not bound to a Table"))
            })?;
        Ok((table.clone(), false))
    }

    fn table_allows(&mut self, table: &BlockId) -> Result<Allows, Error> {
        self.workspace
            .permission_allows(self.permission, &Scope::Table(table.clone()))
    }

    fn may_read(&mut self, table: &BlockId, owned: bool, alias: &str) -> Result<(), Error> {
        if !self.read {
            return Err(Error::App(
                "the caller's Role does not allow reading the App".into(),
            ));
        }
        if !owned && !self.table_allows(table)?.read {
            return Err(Error::Denied {
                capability: Capability::Read,
                table: alias.to_owned(),
            });
        }
        Ok(())
    }

    fn may_write(&mut self, table: &BlockId, owned: bool, alias: &str) -> Result<(), Error> {
        if self.pending.is_none() {
            return Err(Error::App(
                "a query cannot write; only an action can".into(),
            ));
        }
        let allows = self.table_allows(table)?;
        if !owned && !allows.apply && !allows.propose {
            return Err(Error::Denied {
                capability: Capability::Apply,
                table: alias.to_owned(),
            });
        }
        Ok(())
    }

    fn handle(&mut self, request: &Value) -> Result<Value, Error> {
        let name = request
            .get("table")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::App("a request names no Table".into()))?;
        let (table, owned) = self.resolve(name)?;
        let op = request
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match op {
            "get" | "list" => {
                self.may_read(&table, owned, name)?;
                if !self.reads.contains(&table) {
                    self.reads.push(table.clone());
                }
                let was = self.workspace.reader.replace(self.permission.clone());
                let answer = if op == "get" {
                    self.get(&table, request)
                } else {
                    self.list(&table, request, owned)
                };
                self.workspace.reader = was;
                answer
            }
            "insert" | "update" | "remove" => {
                self.may_write(&table, owned, name)?;
                match op {
                    "insert" => self.insert(&table, request),
                    "update" => self.update(&table, request),
                    _ => self.remove(&table, request),
                }
            }
            _ => Err(Error::App(format!(
                "the App asked for an unknown request {op}"
            ))),
        }
    }

    fn get(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table, None)?;
        let row = RowId::stored(text_of(request, "id")?);
        self.workspace.table_doc(table)?;
        let original = self
            .growth
            .as_ref()
            .and_then(|growth| growth.originals.get(&(table.clone(), row.clone())))
            .unwrap_or(&row);
        let (mut shown, uses) = self.workspace.calculated_row_with_uses(table, original)?;
        track_tables(self.reads, uses);
        shown.id = row;
        let hidden = self.hidden(table, &database)?;
        Ok(json!({"rows": [row_json_of(&database, &shown, &hidden)]}))
    }

    fn hidden(&mut self, table: &BlockId, database: &Database) -> Result<Vec<FieldId>, Error> {
        let owned: Vec<BlockId> = self.owned.iter().map(|(known, _)| known.clone()).collect();
        self.workspace
            .hidden_fields(self.permission, table, database, &owned)
    }

    fn list(&mut self, table: &BlockId, request: &Value, owned: bool) -> Result<Value, Error> {
        let database = self.database(table, None)?;
        let hidden = self.hidden(table, &database)?;
        let filters = filters_of(&database, &hidden, request.get("filter"))?;
        let sorts = sorts_of(&database, &hidden, request.get("sort"))?;
        let start = request.get("start").and_then(Value::as_u64).unwrap_or(0);
        let limit = request
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(APP_PAGE_ROWS, |limit| {
                (limit as usize).min(MAX_APP_PAGE_ROWS)
            });
        let query = RowQuery {
            sorts,
            filters,
            start: start as usize,
            ..RowQuery::with_limit(limit)
        };
        if let Some(growth) = &mut self.growth
            && !owned
            && limit > 0
        {
            let sample = RowQuery {
                start: 0,
                limit: MAX_APP_PAGE_ROWS,
                ..query.clone()
            };
            let page = self.workspace.rows_for(self.permission, table, &sample)?;
            track_tables(self.reads, page.uses);
            let target = growth.target;
            let n = page.rows.len();
            if n > 0 && page.count < target {
                let mut rows = Vec::new();
                let mut bytes = 0;
                let cap = liquid_app_runtime::MAX_READ_BYTES_PER_CALL;
                for at in query.start..query.start.saturating_add(limit).min(target) {
                    let (index, replica) = if query.sorts.is_empty() {
                        (at % n, at / n)
                    } else {
                        let index = at * n / target;
                        (index, at - (index * target).div_ceil(n))
                    };
                    let source = &page.rows[index];
                    let mut row = row_json_of(&database, source, &hidden);
                    if replica > 0 {
                        let seed = crate::root_map::seed_of(&[
                            "growth/",
                            table.as_str(),
                            source.id.as_str(),
                            &replica.to_string(),
                        ]);
                        let id = RowId::stored(&format!("{:032x}", u128::from_be_bytes(seed)));
                        row["id"] = json!(id);
                        growth
                            .originals
                            .insert((table.clone(), id), source.id.clone());
                    }
                    bytes += row.to_string().len();
                    if bytes > cap {
                        return Err(Error::App(format!(
                            "App reads more than {cap} bytes in one call"
                        )));
                    }
                    rows.push(row);
                }
                return Ok(json!({"rows": rows}));
            }
        }
        let page = self.workspace.rows_for(self.permission, table, &query)?;
        track_tables(self.reads, page.uses);
        let rows: Vec<Value> = page
            .rows
            .iter()
            .map(|row| row_json_of(&database, row, &hidden))
            .collect();
        Ok(json!({"rows": rows}))
    }

    fn insert(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table, request.get("values"))?;
        let cells = self.given(table, &database, request)?;
        let row = match self.mutate(Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        })? {
            Some(Created::Row(row)) => row,
            _ => return Err(Error::NotFound),
        };
        self.set_cells(table, &row, cells)?;
        Ok(json!({"id": row.as_str()}))
    }

    fn update(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table, request.get("values"))?;
        let row = RowId::stored(text_of(request, "id")?);
        let cells = self.given(table, &database, request)?;
        self.set_cells(table, &row, cells)?;
        Ok(json!({}))
    }

    fn remove(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let row = RowId::stored(text_of(request, "id")?);
        self.mutate(Mutation::RemoveRow {
            block: table.clone(),
            row,
        })?;
        Ok(json!({}))
    }

    fn given(
        &mut self,
        table: &BlockId,
        database: &Database,
        request: &Value,
    ) -> Result<Vec<(FieldId, Cell)>, Error> {
        let cells = cells_of(database, request.get("values"))?;
        let hidden = self.hidden(table, database)?;
        let unread = |field: &&Field| {
            hidden.contains(&field.id) && cells.iter().any(|(given, _)| *given == field.id)
        };
        match database.fields.iter().find(unread) {
            Some(field) => Err(Error::App(format!(
                "the caller's Role does not allow read on what {} links to",
                field.name
            ))),
            None => Ok(cells),
        }
    }

    fn set_cells(
        &mut self,
        table: &BlockId,
        row: &RowId,
        cells: Vec<(FieldId, Cell)>,
    ) -> Result<(), Error> {
        for (field, value) in cells {
            self.mutate(Mutation::SetCell {
                block: table.clone(),
                row: row.clone(),
                field,
                value,
            })?;
        }
        Ok(())
    }

    fn mutate(&mut self, mutation: Mutation) -> Result<Option<Created>, Error> {
        let held = self.holds(&mutation)?;
        let pending = self.pending.as_mut().ok_or(Error::NotAllowed)?;
        let created = track(self.workspace, pending, &mutation)?;
        let made = match &created {
            Some(Created::Row(row)) => Some(row.clone()),
            _ => None,
        };
        pending.held |= held;
        pending.steps.push(Staged { mutation, made });
        Ok(created)
    }

    fn holds(&mut self, mutation: &Mutation) -> Result<bool, Error> {
        if let Some(Scope::Table(table)) = scope_of(mutation)
            && self.owned.iter().any(|(known, _)| *known == table)
            && !self.workspace.protects_table(&table)?
        {
            let mut held = self.workspace.holds_back(self.permission, mutation)?;
            for table in self.workspace.tables_taken(mutation)? {
                held |= self
                    .workspace
                    .scope_gate(self.permission, &Scope::Table(table))?
                    == Gate::Propose;
            }
            return Ok(held);
        }
        Ok(self.workspace.gate(self.permission, mutation)? == Gate::Propose)
    }

    fn database(&mut self, table: &BlockId, writes: Option<&Value>) -> Result<Database, Error> {
        let mut database = self.workspace.database(table)?.ok_or(Error::NotFound)?;
        let mut seen = HashSet::new();
        let duplicates: HashSet<_> = database
            .fields
            .iter()
            .filter(|field| {
                !seen.insert(&field.name)
                    && writes.is_none_or(|values| values.get(&field.name).is_some())
            })
            .map(|field| field.name.clone())
            .collect();
        if duplicates.is_empty() {
            return Ok(database);
        }
        let marked = if self.owned.iter().any(|(id, _)| id == table) {
            crate::database::from_app(self.workspace.table_doc(table)?, table)?
        } else {
            HashSet::new()
        };
        for name in duplicates {
            let mut matching = database
                .fields
                .iter()
                .filter(|f| f.name == name && marked.contains(&f.id));
            if matching.next().is_some() && matching.next().is_none() {
                database
                    .fields
                    .retain(|f| f.name != name || marked.contains(&f.id));
            } else {
                return Err(Error::App(format!("more than one field is named {name}")));
            }
        }
        Ok(database)
    }

    fn request(&mut self, block: &BlockId, request: &Value) -> Result<Value, AppError> {
        self.handle(request).map_err(|error| {
            AppError::new(AppErrorKind::Run, refusal(self.workspace, block, error))
        })
    }
}

fn track_tables(reads: &mut Vec<BlockId>, uses: Vec<Used>) {
    for used in uses {
        if let Used::Table(table) = used
            && !reads.contains(&table)
        {
            reads.push(table);
        }
    }
}

fn refusal<S: Store>(workspace: &mut Workspace<S>, block: &BlockId, error: Error) -> String {
    match error {
        Error::App(message) => message,
        Error::Denied { capability, table } => format!("{capability} on {table} is not allowed"),
        Error::NotFound => {
            let name = workspace
                .doc(&Document::Workspace)
                .ok()
                .and_then(|doc| {
                    let app = crate::model::shown(doc, crate::model::APPS, block.as_str())?;
                    crate::model::string(doc, &app, crate::model::NAME)
                })
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| block.to_string());
            format!("the App “{name}” refers to a Table, row or field that does not exist")
        }
        other => format!("the App's request failed: {other:?}"),
    }
}

fn text_of<'a>(request: &'a Value, key: &str) -> Result<&'a str, Error> {
    request
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::App(format!("a request names no {key}")))
}

fn field_named<'a>(database: &'a Database, name: &str) -> Result<&'a Field, Error> {
    database
        .fields
        .iter()
        .find(|field| field.name == name)
        .ok_or_else(|| Error::App(format!("the Table has no field named {name}")))
}

fn readable_field<'a>(
    database: &'a Database,
    hidden: &[FieldId],
    name: &str,
) -> Result<&'a Field, Error> {
    let field = field_named(database, name)?;
    if hidden.contains(&field.id) {
        return Err(Error::App(format!(
            "the caller's Role does not allow read on {name}, so rows cannot be sorted or filtered by it"
        )));
    }
    Ok(field)
}

fn filters_of(
    database: &Database,
    hidden: &[FieldId],
    value: Option<&Value>,
) -> Result<Vec<Filter>, Error> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let object = value
        .as_object()
        .ok_or_else(|| Error::App("a filter names field values".into()))?;
    object
        .iter()
        .map(|(name, given)| {
            let field = readable_field(database, hidden, name)?;
            let matches = if given.is_null() {
                Match::Empty
            } else {
                Match::of(cell_of(field, given)?)
            };
            let filter = Filter {
                field: field.id.clone(),
                matches,
            };
            check_filter(database, &filter).map_err(|_| not_taken(field))?;
            Ok(filter)
        })
        .collect()
}

fn sorts_of(
    database: &Database,
    hidden: &[FieldId],
    value: Option<&Value>,
) -> Result<Vec<Sort>, Error> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let field = readable_field(database, hidden, text_of(value, "field")?)?;
    let sort = Sort {
        field: field.id.clone(),
        descending: value.get("desc").and_then(Value::as_bool).unwrap_or(false),
    };
    check_sort(database, &sort)
        .map_err(|_| Error::App(format!("rows cannot be sorted by field {}", field.name)))?;
    Ok(vec![sort])
}

fn cells_of(database: &Database, value: Option<&Value>) -> Result<Vec<(FieldId, Cell)>, Error> {
    let object = value
        .and_then(Value::as_object)
        .ok_or_else(|| Error::App("the values are named fields".into()))?;
    object
        .iter()
        .map(|(name, given)| {
            let field = field_named(database, name)?;
            Ok((field.id.clone(), cell_of(field, given)?))
        })
        .collect()
}

fn not_taken(field: &Field) -> Error {
    let takes = match field.kind {
        FieldKind::Link if field.several => "a list of row IDs",
        FieldKind::Link => "one row ID or a list with at most one row ID",
        FieldKind::Text => "text",
        FieldKind::Date => "a date such as 2026-12-31",
        FieldKind::Number => "a number",
        FieldKind::Id => "an ID with the field's prefix",
        FieldKind::Checkbox => "true or false",
        FieldKind::Select if field.several => "option names",
        FieldKind::Select => "an option name",
        _ => return Error::App(format!("an App cannot set field {}", field.name)),
    };
    Error::App(format!("field {} takes {takes}", field.name))
}

fn cell_of(field: &Field, value: &Value) -> Result<Cell, Error> {
    let refused = || not_taken(field);
    Ok(match (field.kind, value) {
        (_, Value::Null) => Cell::Empty,
        (FieldKind::Text, Value::String(text)) => Cell::Text(text.clone()),
        (FieldKind::Date, Value::String(day)) => {
            Cell::Date(crate::stored_date(day).ok_or_else(refused)?)
        }
        (FieldKind::Number, Value::Number(number)) => {
            Cell::Number(number.as_f64().ok_or_else(refused)?)
        }
        (FieldKind::Id, Value::String(id)) => field.typed_id(id).ok_or_else(refused)?,
        (FieldKind::Checkbox, Value::Bool(checked)) => Cell::Checkbox(*checked),
        (FieldKind::Select, Value::String(name)) => Cell::Select(option_named(field, name)?),
        (FieldKind::Select, Value::Array(names)) if names.is_empty() => Cell::Empty,
        (FieldKind::Select, Value::Array(names)) => Cell::Options(
            names
                .iter()
                .map(|name| option_named(field, name.as_str().ok_or_else(refused)?))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        (FieldKind::Link, Value::String(id)) if !field.several => {
            Cell::Links(vec![RowId::stored(id)])
        }
        (FieldKind::Link, Value::Array(ids))
            if !field.several && ids.windows(2).any(|pair| pair[0] != pair[1]) =>
        {
            return Err(refused());
        }
        (FieldKind::Link, Value::Array(ids)) => Cell::Links(
            ids.iter()
                .map(|id| id.as_str().map(RowId::stored).ok_or_else(refused))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        _ => return Err(refused()),
    })
}

fn option_named(field: &Field, name: &str) -> Result<OptionId, Error> {
    field
        .options
        .iter()
        .find(|option| option.name == name)
        .map(|option| option.id.clone())
        .ok_or_else(|| Error::App(format!("field {} has no option named {name}", field.name)))
}

fn row_json_of(database: &Database, row: &Row, hidden: &[FieldId]) -> Value {
    let (fields, withheld) = row_fields(database, row, hidden);
    let mut listed = json!({"id": row.id.as_str(), "fields": fields});
    if !withheld.is_empty() {
        listed["hidden"] = json!(withheld);
    }
    listed
}
