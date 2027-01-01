use automerge::transaction::Transactable;
use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Host};
use serde_json::{Value, json};

use crate::agent::{Gate, scope_of};
use crate::app::{AppBlock, AppCall, AppRuntime, Declaration, Hosted, app_error, validate_args};
use crate::automation::starts_automations;
use crate::database::Database;
use crate::database_query::{Filter, Match, RowQuery, Sort, check_filter, check_sort};
use crate::proposal::Staged;
use crate::role::Scope;
use crate::row_json::row_fields;
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::workspace_commit::trigger;
use crate::{
    Action, ActionId, Actor, Allows, Applied, AreaId, BlockId, Capability, Cell, Changed, Created,
    Document, Error, Field, FieldId, FieldKind, IndexWrite, MemoryStore, Mutation, Operation,
    OptionId, Origin, PageId, Permission, Place, Row, RowId, Trigger,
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
        let args = lease.args.take();
        let mut worker = lease.prepare()?;
        let outcome = {
            let mut host = Leased {
                workspace: self,
                lease: &mut lease,
            };
            worker.call_with(&format!("queries.{query}"), &[args], &mut host)
        };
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
    ) -> Result<QueryLease, Error> {
        self.check_call(call)?;
        let app = self.app(page, block)?;
        let area = self.app_area(block)?;
        if !self.app_allows(&call.permission, &area, block, None)?.read {
            return Err(Error::App(format!(
                "the caller's Role does not allow reading the App for {query}"
            )));
        }
        let cached = self.app_hosts.remove(block);
        let runtime = if cached.is_none() {
            Some(self.app_runtime()?)
        } else {
            None
        };
        self.leased += 1;
        self.app_leases.insert(block.clone(), self.leased);
        Ok(QueryLease {
            block: block.clone(),
            query: query.to_owned(),
            args,
            call: call.clone(),
            area,
            app,
            runtime,
            cached,
            declaration: None,
            reads: Vec::new(),
            number: self.leased,
        })
    }

    pub fn query_read(
        &mut self,
        lease: &mut QueryLease,
        request: &Value,
    ) -> Result<Value, AppError> {
        let declaration = lease
            .declaration
            .as_ref()
            .or_else(|| lease.cached.as_ref().map(|host| &host.declaration))
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "the App query is not prepared"))?;
        let mut access = Access::new(
            self,
            &lease.call,
            &lease.area,
            &lease.block,
            declaration,
            &lease.app,
            None,
        )
        .map_err(|error| AppError::new(AppErrorKind::Run, refusal(error)))?;
        let value = access.request(request);
        for read in access.reads {
            if !lease.reads.contains(&read) {
                lease.reads.push(read);
            }
        }
        value
    }

    pub fn finish_query(
        &mut self,
        mut lease: QueryLease,
        worker: Option<AppWorker>,
        outcome: Result<Value, AppError>,
    ) -> Result<QueryRun, Error> {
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
        let value = outcome.map_err(app_error)?;
        Ok(QueryRun {
            value,
            reads: lease.reads,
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
        self.run_action_from(page, block, call, action, args, None)
    }

    pub fn run_action_from(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        action: &str,
        args: Value,
        shown: Option<ShownApp<'_>>,
    ) -> Result<ActionRun, Error> {
        let app = shown.map(|shown| shown.app);
        let (value, mut pending) = self.act(page, block, call, action, args, app)?;
        pending.unasked = shown.is_some_and(|shown| !shown.pressed);
        if pending.held {
            self.rollback();
            let applied = self.propose_staged(
                call.actor.clone(),
                call.origin.clone(),
                call.permission.clone(),
                pending.steps,
                Some((block.clone(), action.to_owned())),
            )?;
            return Ok(ActionRun {
                value,
                applied: Some(applied),
            });
        }
        let applied = self.commit_app_action(call, block, action, pending, None)?;
        Ok(ActionRun { value, applied })
    }

    fn act(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        action: &str,
        args: Value,
        shown: Option<&AppBlock>,
    ) -> Result<(Value, Pending), Error> {
        self.check_call(call)?;
        let app = self.app(page, block)?;
        if shown.is_some_and(|shown| *shown != app) {
            return Err(Error::App("the App changed before the action ran".into()));
        }
        let area = self.app_area(block)?;
        self.hosting(block, &app, |workspace, hosted| {
            let declared = hosted
                .declaration
                .actions
                .iter()
                .find(|declared| declared.name == action)
                .ok_or_else(|| Error::App(format!("the App has no action named {action}")))?;
            if !workspace
                .app_allows(&call.permission, &area, block, Some(action))?
                .apply
            {
                return Err(Error::App(format!(
                    "the caller's Role does not allow running {action}"
                )));
            }
            validate_args(&declared.args, &args)?;
            let mut access = Access::new(
                workspace,
                call,
                &area,
                block,
                &hosted.declaration,
                &app,
                Some(action),
            )?;
            let outcome =
                hosted
                    .worker
                    .call_with(&format!("actions.{action}"), &[args], &mut access);
            let pending = access.pending;
            match outcome {
                Ok(value) => Ok((value, pending)),
                Err(error) => {
                    workspace.rollback();
                    Err(app_error(error))
                }
            }
        })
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
            fired,
            unasked,
            ..
        } = pending;
        let starts = !unasked && starts_automations(&call.actor);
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
        self.record(record, &touched, Vec::new(), index, &mut changed)?;
        self.settle_files(&mut changed);
        let ran = self.run_fired(starts, &fired, &id, &mut changed);
        Ok(Some(Applied {
            ran,
            ..Applied::new(id, changed)
        }))
    }
}

#[derive(Clone, Copy)]
pub struct ShownApp<'a> {
    pub app: &'a AppBlock,
    pub pressed: bool,
}

pub struct QueryLease {
    block: BlockId,
    query: String,
    args: Value,
    call: AppCall,
    area: AreaId,
    app: AppBlock,
    runtime: Option<AppRuntime>,
    cached: Option<Hosted>,
    declaration: Option<Declaration>,
    reads: Vec<BlockId>,
    number: u64,
}

impl QueryLease {
    pub fn arguments(&self) -> Value {
        self.args.clone()
    }

    pub fn reads(&self) -> &[BlockId] {
        &self.reads
    }

    pub fn prepare(&mut self) -> Result<AppWorker, Error> {
        let hosted = Hosted::ready(
            self.cached.take(),
            || self.runtime.take().ok_or(Error::NotFound),
            &self.app,
        )?;
        let declared = hosted.declaration.queries.contains(&self.query);
        self.declaration = Some(hosted.declaration);
        if !declared {
            return Err(Error::App(format!(
                "the App has no query named {}",
                self.query
            )));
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
        let (value, pending) = self.act(page, block, call, action, args, None)?;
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
    lease: &'a mut QueryLease,
}

impl<S: Store> Host for Leased<'_, S> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        self.workspace.query_read(self.lease, request)
    }
}

#[derive(Default)]
struct Pending {
    touched: Vec<Document>,
    changed: Vec<Changed>,
    index: Vec<IndexWrite>,
    fired: Vec<(Trigger, RowId)>,
    steps: Vec<Staged>,
    held: bool,
    unasked: bool,
}

fn track<S: Store>(
    workspace: &mut Workspace<S>,
    pending: &mut Pending,
    mutation: &Mutation,
) -> Result<Option<Created>, Error> {
    let written = workspace.write(mutation, false)?;
    let index = workspace.index_writes(mutation, &written, None)?;
    let created = written.created;
    pending.fired.extend(trigger(mutation, created.as_ref()));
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

pub(crate) struct Access<'a, S: Store> {
    workspace: &'a mut Workspace<S>,
    permission: &'a Permission,
    owned: Vec<(BlockId, String)>,
    declared: &'a Declaration,
    app: &'a AppBlock,
    read: bool,
    action: bool,
    reads: Vec<BlockId>,
    pending: Pending,
}

impl<'a, S: Store> Access<'a, S> {
    fn new(
        workspace: &'a mut Workspace<S>,
        call: &'a AppCall,
        area: &AreaId,
        block: &BlockId,
        declared: &'a Declaration,
        app: &'a AppBlock,
        action: Option<&str>,
    ) -> Result<Self, Error> {
        let owned = workspace.owned_tables(block)?;
        let read = workspace
            .app_allows(&call.permission, area, block, action)?
            .read;
        Ok(Self {
            workspace,
            permission: &call.permission,
            owned,
            declared,
            app,
            read,
            action: action.is_some(),
            reads: Vec::new(),
            pending: Pending::default(),
        })
    }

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
        if !self.action {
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
                    self.list(&table, request)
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
        let database = self.database(table)?;
        let row = RowId::stored(text_of(request, "id")?);
        self.workspace.table_doc(table)?;
        let shown = self.workspace.calculated_row(table, &row)?;
        let hidden = self.hidden(table, &database)?;
        Ok(json!({"rows": [row_json_of(&database, &shown, &hidden)]}))
    }

    fn hidden(&mut self, table: &BlockId, database: &Database) -> Result<Vec<FieldId>, Error> {
        let owned: Vec<BlockId> = self.owned.iter().map(|(known, _)| known.clone()).collect();
        self.workspace
            .hidden_fields(self.permission, table, database, &owned)
    }

    fn list(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table)?;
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
        let page = self.workspace.rows_for(self.permission, table, &query)?;
        let rows: Vec<Value> = page
            .rows
            .iter()
            .map(|row| row_json_of(&database, row, &hidden))
            .collect();
        Ok(json!({"rows": rows}))
    }

    fn insert(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table)?;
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
        let database = self.database(table)?;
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
        let created = track(self.workspace, &mut self.pending, &mutation)?;
        let made = match &created {
            Some(Created::Row(row)) => Some(row.clone()),
            _ => None,
        };
        self.pending.held |= held;
        self.pending.steps.push(Staged { mutation, made });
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

    fn database(&mut self, table: &BlockId) -> Result<Database, Error> {
        self.workspace.database(table)?.ok_or(Error::NotFound)
    }
}

impl<S: Store> Host for Access<'_, S> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        self.handle(request)
            .map_err(|error| AppError::new(AppErrorKind::Run, refusal(error)))
    }
}

fn refusal(error: Error) -> String {
    match error {
        Error::App(message) => message,
        Error::Denied { capability, table } => format!("{capability} on {table} is not allowed"),
        Error::NotFound => "the App refers to a Table, row or field that does not exist".into(),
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
    Error::App(format!("field {} does not take that value", field.name))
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
