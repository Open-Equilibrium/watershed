use automerge::transaction::Transactable;
use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Host};
use serde_json::{Map, Value, json};

use crate::agent::{Gate, scope_of, sensitive_kind};
use crate::app::{AppBlock, AppCall, AppRuntime, Declaration, Hosted, app_error, validate_args};
use crate::database::Database;
use crate::database_query::{Filter, GroupUnit, Match, RowQuery, Sort};
use crate::proposal::Staged;
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_commit::trigger;
use crate::{
    Action, ActionId, Actor, Allows, Applied, AreaId, BlockId, Capability, Cell, Changed, Created,
    Document, Error, Field, FieldId, FieldKind, IndexWrite, Mutation, Operation, OptionId, Origin,
    PageId, Permission, Place, Row, RowId, Trigger,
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
    pub fn run_query(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        query: &str,
    ) -> Result<QueryRun, Error> {
        self.run_query_with(page, block, call, query, Value::Null)
    }

    pub fn run_query_with(
        &mut self,
        page: &PageId,
        block: &BlockId,
        call: &AppCall,
        query: &str,
        args: Value,
    ) -> Result<QueryRun, Error> {
        let mut lease = self.lease_query(page, block, call, query, args.clone())?;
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
        let area = self.app_area(block)?;
        if self.app_allows(&call.permission, &area, block, None)?.read {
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
        let (worker, declaration, runtime) = match self.app_hosts.remove(block) {
            Some(hosted) => (Some(hosted.worker), Some(hosted.declaration), None),
            None => (None, None, Some(self.app_runtime()?)),
        };
        Ok(QueryLease {
            block: block.clone(),
            query: query.to_owned(),
            args,
            call: call.clone(),
            area,
            app,
            runtime,
            worker,
            declaration,
            reads: Vec::new(),
            epoch: self.host_epoch,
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
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "the App query is not prepared"))?;
        let connections = connections_of(declaration, &lease.app);
        let mut access = Access::new(
            self,
            &lease.call,
            lease.area.clone(),
            &lease.block,
            connections,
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
        if let (Some(worker), Some(declaration)) = (worker, lease.declaration.take())
            && lease.epoch == self.host_epoch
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
        self.check_call(call)?;
        let app = self.app(page, block)?;
        let area = self.app_area(block)?;
        let (value, pending) = self.hosting(block, &app, |workspace, hosted| {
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
                area,
                block,
                connections_of(&hosted.declaration, &app),
                Some(action.to_owned()),
            )?;
            let outcome =
                hosted
                    .worker
                    .call_with(&format!("actions.{action}"), &[args], &mut access);
            let pending = access.into_pending();
            match outcome {
                Ok(value) => Ok((value, pending)),
                Err(error) => {
                    workspace.rollback();
                    Err(app_error(error))
                }
            }
        })?;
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
            index,
            fired,
            ..
        } = pending;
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
        match self.refresh_section_values(&mut touched, Some(changed.as_slice())) {
            Ok(more) => changed.extend(more),
            Err(error) => {
                self.rollback();
                return Err(error);
            }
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
            approver,
        };
        self.record(record, &touched, Vec::new(), index)?;
        let mut ran = Vec::new();
        for (trigger, row) in &fired {
            ran.extend(self.run_triggered(trigger, row, Some(&id)));
        }
        Ok(Some(Applied {
            action: id,
            created: None,
            changed,
            ran,
        }))
    }
}

pub struct QueryLease {
    block: BlockId,
    query: String,
    args: Value,
    call: AppCall,
    area: AreaId,
    app: AppBlock,
    runtime: Option<AppRuntime>,
    worker: Option<AppWorker>,
    declaration: Option<Declaration>,
    reads: Vec<BlockId>,
    epoch: u64,
}

impl QueryLease {
    pub fn arguments(&self) -> Value {
        self.args.clone()
    }

    pub fn prepare(&mut self) -> Result<AppWorker, Error> {
        let mut worker = match self.worker.take() {
            Some(worker) => worker,
            None => {
                let runtime = self.runtime.take().ok_or(Error::NotFound)?;
                AppWorker::spawn(&runtime.program, runtime.confinement).map_err(app_error)?
            }
        };
        if self.declaration.is_none() || !worker.loads(&self.app.entry, &self.app.files) {
            let report = worker
                .load(&self.app.entry, self.app.files.clone())
                .map_err(app_error)?;
            self.declaration = Some(Declaration::read(report.declaration)?);
        }
        let declared = self
            .declaration
            .as_ref()
            .is_some_and(|declaration| declaration.queries.contains(&self.query));
        if !declared {
            return Err(Error::App(format!(
                "the App has no query named {}",
                self.query
            )));
        }
        Ok(worker)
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
}

fn track<S: Store>(
    workspace: &mut Workspace<S>,
    pending: &mut Pending,
    mutation: &Mutation,
) -> Result<Option<Created>, Error> {
    let written = workspace.write(mutation)?;
    let index = workspace.index_writes(mutation, &written, None)?;
    let created = written.created.clone();
    pending.fired.extend(trigger(mutation, created.as_ref()));
    pending.touched.extend(written.touched);
    pending.changed.extend(written.changed);
    pending.index.extend(index);
    Ok(created)
}

fn renamed(mutation: &mut Mutation, from: &RowId, to: &RowId) {
    if let Mutation::SetCell { row, .. }
    | Mutation::SetCells { row, .. }
    | Mutation::RemoveRow { row, .. } = mutation
        && row == from
    {
        *row = to.clone();
    }
}

fn connections_of(declaration: &Declaration, app: &AppBlock) -> Vec<(String, Option<BlockId>)> {
    declaration
        .connections
        .iter()
        .map(|alias| (alias.clone(), app.connections.get(alias).cloned()))
        .collect()
}

pub(crate) struct Access<'a, S: Store> {
    workspace: &'a mut Workspace<S>,
    permission: Permission,
    owned: Vec<(BlockId, String)>,
    connections: Vec<(String, Option<BlockId>)>,
    read: bool,
    action: Option<String>,
    reads: Vec<BlockId>,
    pending: Pending,
}

impl<'a, S: Store> Access<'a, S> {
    fn new(
        workspace: &'a mut Workspace<S>,
        call: &AppCall,
        area: AreaId,
        app: &BlockId,
        connections: Vec<(String, Option<BlockId>)>,
        action: Option<String>,
    ) -> Result<Self, Error> {
        let owned = workspace.owned_tables(app)?;
        let read = workspace
            .app_allows(&call.permission, &area, app, action.as_deref())?
            .read;
        Ok(Self {
            workspace,
            permission: call.permission.clone(),
            owned,
            connections,
            read,
            action,
            reads: Vec::new(),
            pending: Pending::default(),
        })
    }

    fn into_pending(self) -> Pending {
        self.pending
    }

    fn resolve(&self, name: &str) -> Result<(BlockId, bool), Error> {
        if let Some((table, _)) = self.owned.iter().find(|(_, known)| known == name) {
            return Ok((table.clone(), true));
        }
        match self.connections.iter().find(|(alias, _)| alias == name) {
            Some((_, Some(table))) => Ok((table.clone(), false)),
            Some((alias, None)) => Err(Error::App(format!(
                "the connection {alias} is not bound to a Table"
            ))),
            None => Err(Error::App(format!(
                "the App is not connected to a Table named {name}"
            ))),
        }
    }

    fn table_allows(&mut self, table: &BlockId) -> Result<Allows, Error> {
        self.workspace
            .permission_allows(&self.permission, &Scope::Table(table.clone()))
    }

    fn name_of(&mut self, table: &BlockId) -> Result<String, Error> {
        Ok(self.workspace.table_name(table)?.unwrap_or_default())
    }

    fn may_read(&mut self, table: &BlockId, owned: bool) -> Result<(), Error> {
        if !self.read {
            return Err(Error::App(
                "the caller's Role does not allow reading the App".into(),
            ));
        }
        if !owned && !self.table_allows(table)?.read {
            let table = self.name_of(table)?;
            return Err(Error::Denied {
                capability: Capability::Read,
                table,
            });
        }
        Ok(())
    }

    fn may_write(&mut self, table: &BlockId, owned: bool) -> Result<(), Error> {
        if self.action.is_none() {
            return Err(Error::App(
                "a query cannot write; only an action can".into(),
            ));
        }
        let allows = self.table_allows(table)?;
        if !owned && !allows.apply && !allows.propose {
            let table = self.name_of(table)?;
            return Err(Error::Denied {
                capability: Capability::Apply,
                table,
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
                self.may_read(&table, owned)?;
                if !self.reads.contains(&table) {
                    self.reads.push(table.clone());
                }
                if op == "get" {
                    self.get(&table, request)
                } else {
                    self.list(&table, request)
                }
            }
            "insert" | "update" | "remove" => {
                self.may_write(&table, owned)?;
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
        let (_, index) = self.workspace.table_index(table)?;
        let cells: Vec<(FieldId, Cell)> = index
            .cells(&row)
            .ok_or(Error::NotFound)?
            .iter()
            .map(|(field, cell)| (FieldId::stored(field), cell.clone()))
            .collect();
        Ok(json!({"rows": [row_json(&database, &row, &cells, &[], &[])]}))
    }

    fn list(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table)?;
        let filters = filters_of(&database, request.get("filter"))?;
        let sorts = sorts_of(&database, request.get("sort"))?;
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
            unit: GroupUnit::default(),
            within: None,
            start: start as usize,
            limit,
            search: None,
            totals: Vec::new(),
        };
        let page = self.workspace.rows(table, &query)?;
        let hidden = self.workspace.hidden_fields(&self.permission, &database)?;
        let rows: Vec<Value> = page
            .rows
            .iter()
            .map(|row| row_json_of(&database, row, &hidden))
            .collect();
        Ok(json!({"rows": rows}))
    }

    fn insert(&mut self, table: &BlockId, request: &Value) -> Result<Value, Error> {
        let database = self.database(table)?;
        let cells = cells_of(&database, request.get("values"))?;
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
        let cells = cells_of(&database, request.get("values"))?;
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
        let owned_table = matches!(
            scope_of(mutation),
            Some(Scope::Table(table)) if self.owned.iter().any(|(known, _)| *known == table)
        );
        if owned_table {
            return Ok(match sensitive_kind(mutation) {
                Some(kind) => self.workspace.sensitive_in(&self.permission, kind)?,
                None => false,
            });
        }
        Ok(self.workspace.gate(&self.permission, mutation)? == Gate::Propose)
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

fn filters_of(database: &Database, value: Option<&Value>) -> Result<Vec<Filter>, Error> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let object = value
        .as_object()
        .ok_or_else(|| Error::App("a filter names field values".into()))?;
    object
        .iter()
        .map(|(name, given)| {
            let field = field_named(database, name)?;
            let matches = if given.is_null() {
                Match::Empty
            } else {
                Match::Is(cell_of(field, given)?)
            };
            Ok(Filter {
                field: field.id.clone(),
                matches,
            })
        })
        .collect()
}

fn sorts_of(database: &Database, value: Option<&Value>) -> Result<Vec<Sort>, Error> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let field = field_named(database, text_of(value, "field")?)?;
    Ok(vec![Sort {
        field: field.id.clone(),
        descending: value.get("desc").and_then(Value::as_bool).unwrap_or(false),
    }])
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

fn cell_of(field: &Field, value: &Value) -> Result<Cell, Error> {
    let refused = || Error::App(format!("field {} does not take that value", field.name));
    Ok(match (field.kind, value) {
        (_, Value::Null) => Cell::Empty,
        (FieldKind::Text, Value::String(text)) => Cell::Text(text.clone()),
        (FieldKind::Date, Value::String(day)) => Cell::Date(day.clone()),
        (FieldKind::Number, Value::Number(number)) => {
            Cell::Number(number.as_f64().ok_or_else(refused)?)
        }
        (FieldKind::Checkbox, Value::Bool(checked)) => Cell::Checkbox(*checked),
        (FieldKind::Select, Value::String(name)) => Cell::Select(option_named(field, name)?),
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
    row_json(database, &row.id, &row.cells, &row.computed, hidden)
}

fn row_json(
    database: &Database,
    row: &RowId,
    cells: &[(FieldId, Cell)],
    computed: &[(FieldId, crate::Value)],
    hidden: &[FieldId],
) -> Value {
    let mut fields = Map::new();
    let mut withheld = Vec::new();
    for field in &database.fields {
        let value = match computed.iter().find(|(id, _)| *id == field.id) {
            Some(_) if hidden.contains(&field.id) => {
                withheld.push(field.name.clone());
                Value::Null
            }
            Some((_, value)) => value_json(value),
            None => cells
                .iter()
                .find(|(id, _)| *id == field.id)
                .map_or(Value::Null, |(_, cell)| cell_json(field, cell)),
        };
        fields.insert(field.name.clone(), value);
    }
    let mut listed = json!({"id": row.as_str(), "fields": fields});
    if !withheld.is_empty() {
        listed["hidden"] = json!(withheld);
    }
    listed
}

fn cell_json(field: &Field, cell: &Cell) -> Value {
    match cell {
        Cell::Empty => Value::Null,
        Cell::Text(text) | Cell::Date(text) => json!(text),
        Cell::Number(number) => json!(number),
        Cell::Checkbox(checked) => json!(checked),
        Cell::Select(option) => field
            .options
            .iter()
            .find(|known| known.id == *option)
            .map_or(Value::Null, |known| json!(known.name)),
        Cell::Files(files) => json!(
            files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
        ),
        Cell::Links(rows) => json!(rows.iter().map(RowId::as_str).collect::<Vec<_>>()),
    }
}

fn value_json(value: &crate::Value) -> Value {
    match value {
        crate::Value::Blank => Value::Null,
        crate::Value::Number(number) => json!(number),
        crate::Value::Text(text) => json!(text),
        crate::Value::Bool(checked) => json!(checked),
        crate::Value::Error(_) => json!(value.to_string()),
    }
}
