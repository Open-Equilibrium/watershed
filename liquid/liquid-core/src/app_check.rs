use std::collections::BTreeMap;

use automerge::ROOT;
use automerge::transaction::Transactable;
use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Host};
use serde_json::{Value, json};

use crate::app::{Declaration, ENTRY, put_connections, put_files};
use crate::store::Store;
use crate::workspace::{Loaded, Workspace};
use crate::{AppCall, BlockId, Document, Error, MemoryStore, PageId};

const VIEW: u64 = 1;

pub const MAX_CHECK_SESSIONS: usize = 8;

pub(crate) struct AppCheck {
    fork: Workspace<MemoryStore>,
    page: PageId,
    block: BlockId,
    call: AppCall,
    opened: u64,
    worker: Option<AppWorker>,
    built: bool,
    declaration: Value,
    watched: BTreeMap<u64, (String, Value)>,
    tree: Value,
    presses: usize,
    actions: usize,
    errors: Vec<String>,
}

impl AppCheck {
    pub(crate) fn open<S: Store>(
        real: &mut Workspace<S>,
        page: PageId,
        block: BlockId,
        call: AppCall,
        draft: (&BTreeMap<String, String>, &BTreeMap<String, BlockId>),
        entry: &str,
    ) -> Result<Self, Error> {
        let (files, bindings) = draft;
        let fork = real.check_fork(&page, &block, entry, files, bindings)?;
        let mut check = Self {
            fork,
            page,
            block,
            call,
            opened: 0,
            worker: None,
            built: false,
            declaration: Value::Null,
            watched: BTreeMap::new(),
            tree: Value::Null,
            presses: 0,
            actions: 0,
            errors: Vec::new(),
        };
        check.start();
        Ok(check)
    }

    fn start(&mut self) {
        let outcome = self
            .fork
            .app_runtime()
            .and_then(|runtime| {
                let app = self.fork.app(&self.page, &self.block)?;
                Ok((runtime, app))
            })
            .map_err(error_text);
        let (runtime, app) = match outcome {
            Ok(found) => found,
            Err(message) => return self.errors.push(message),
        };
        let mut worker = match AppWorker::spawn(&runtime.program, runtime.confinement) {
            Ok(worker) => worker,
            Err(error) => return self.errors.push(error.message().to_owned()),
        };
        match worker.load(&app.entry, app.files) {
            Ok(report) => {
                self.built = true;
                self.declaration = report.declaration;
            }
            Err(error) => return self.errors.push(error.message().to_owned()),
        }
        if let Err(error) = self.reconcile() {
            return self.errors.push(error_text(error));
        }
        let opened = {
            let mut host = Check::new(self);
            worker.open_view(VIEW, &mut host)
        };
        match opened {
            Ok(tree) => self.tree = tree,
            Err(error) => self.errors.push(error.message().to_owned()),
        }
        self.worker = Some(worker);
    }

    fn reconcile(&mut self) -> Result<(), Error> {
        let declared = Declaration::read(self.declaration.clone())?;
        let area = self.fork.app_area(&self.block)?;
        let written = self
            .fork
            .reconcile_app(&self.block, &area, &declared, true)?;
        for (document, doc) in written.new {
            self.fork.docs.insert(document, Loaded::new(doc, 0));
        }
        Ok(())
    }

    pub(crate) fn press(&mut self, handler: u64, value: Option<String>) -> Result<(), Error> {
        let value = typed(element_kind(&self.tree, handler).as_deref(), value)?;
        let mut worker = self
            .worker
            .take()
            .ok_or_else(|| Error::App("the check shows no UI to press".into()))?;
        self.presses += 1;
        let mut host = Check::new(self);
        let latest = match worker.view_event(VIEW, handler, value, &mut host) {
            Ok(tree) => Some(tree),
            Err(error) => {
                host.errors.push(error.message().to_owned());
                None
            }
        };
        let refreshed = if host.changed {
            host.refresh(&mut worker)
        } else {
            None
        };
        if let Some(tree) = refreshed.or(latest) {
            self.tree = tree;
        }
        self.worker = Some(worker);
        Ok(())
    }

    pub(crate) fn report(&self) -> Value {
        json!({
            "built": self.built,
            "errors": self.errors,
            "declaration": self.declaration,
            "ui": text_list(&self.tree),
            "presses": self.presses,
            "actions": self.actions,
        })
    }

    pub(crate) fn passed(&self) -> Result<(usize, usize), Vec<String>> {
        if self.errors.is_empty() {
            Ok((self.actions, self.presses))
        } else {
            Err(self.errors.clone())
        }
    }
}

fn error_text(error: Error) -> String {
    liquid_channel::Failure::from(error).error
}

fn refusal(error: Error) -> AppError {
    AppError::new(AppErrorKind::Run, error_text(error))
}

struct Check<'a> {
    fork: &'a mut Workspace<MemoryStore>,
    page: &'a PageId,
    block: &'a BlockId,
    call: &'a AppCall,
    watched: &'a mut BTreeMap<u64, (String, Value)>,
    actions: &'a mut usize,
    errors: &'a mut Vec<String>,
    changed: bool,
}

impl<'a> Check<'a> {
    fn new(session: &'a mut AppCheck) -> Self {
        Self {
            fork: &mut session.fork,
            page: &session.page,
            block: &session.block,
            call: &session.call,
            watched: &mut session.watched,
            actions: &mut session.actions,
            errors: &mut session.errors,
            changed: false,
        }
    }

    fn query(&mut self, name: &str, args: Value) -> Result<Value, Error> {
        self.fork
            .run_query_with(self.page, self.block, self.call, name, args)
            .map(|run| run.value)
    }

    fn refresh(&mut self, worker: &mut AppWorker) -> Option<Value> {
        let watched: Vec<(u64, (String, Value))> = self
            .watched
            .iter()
            .map(|(slot, watch)| (*slot, watch.clone()))
            .collect();
        let mut latest = None;
        for (slot, (name, args)) in watched {
            let pushed = match self.query(&name, args) {
                Ok(value) => worker.view_push(VIEW, slot, value, self),
                Err(error) => {
                    let message = error_text(error);
                    self.errors.push(message.clone());
                    worker.view_fail(VIEW, slot, &message, self)
                }
            };
            match pushed {
                Ok(tree) => latest = Some(tree),
                Err(error) => self.errors.push(error.message().to_owned()),
            }
        }
        latest
    }
}

impl Host for Check<'_> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        let outcome = match request["op"].as_str() {
            Some("watch") => self.watch(request),
            Some("action") => self.action(request),
            _ => Err(AppError::new(
                AppErrorKind::Run,
                "a view reads its data through its queries",
            )),
        };
        if let Err(error) = &outcome {
            self.errors.push(error.message().to_owned());
        }
        outcome
    }
}

impl Check<'_> {
    fn watch(&mut self, request: &Value) -> Result<Value, AppError> {
        let slot = request["slot"]
            .as_u64()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "a watch names no slot"))?;
        let name = request["name"]
            .as_str()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "a watch names no query"))?
            .to_owned();
        let args = request["args"].clone();
        self.watched.insert(slot, (name.clone(), args.clone()));
        let value = self.query(&name, args).map_err(refusal)?;
        Ok(json!({"value": value}))
    }

    fn action(&mut self, request: &Value) -> Result<Value, AppError> {
        let name = request["name"]
            .as_str()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "an action names no action"))?
            .to_owned();
        let args = request["args"].clone();
        let run = self
            .fork
            .run_action(self.page, self.block, self.call, &name, args)
            .map_err(refusal)?;
        *self.actions += 1;
        self.changed = true;
        Ok(run.value)
    }
}

fn typed(kind: Option<&str>, value: Option<String>) -> Result<Value, Error> {
    let Some(text) = value else {
        return Ok(Value::Null);
    };
    let wrong = || {
        Error::App(format!(
            "{text} is no value for a {}",
            kind.unwrap_or("button")
        ))
    };
    Ok(match kind {
        Some("NumberField" | "Table") => json!(text.parse::<f64>().map_err(|_| wrong())?),
        Some("Checkbox") => json!(text.parse::<bool>().map_err(|_| wrong())?),
        _ => json!(text),
    })
}

fn handler_of(props: &Value) -> Option<u64> {
    props
        .as_object()?
        .values()
        .find_map(|prop| prop.get("handler")?.as_u64())
}

fn element_kind(tree: &Value, handler: u64) -> Option<String> {
    let kind = tree["type"].as_str();
    if kind.is_some() && handler_of(&tree["props"]) == Some(handler) {
        return kind.map(str::to_owned);
    }
    tree["children"]
        .as_array()?
        .iter()
        .find_map(|child| element_kind(child, handler))
}

pub(crate) fn text_list(tree: &Value) -> String {
    let mut lines = Vec::new();
    lines_of(tree, 0, &mut lines);
    lines.join("\n")
}

fn lines_of(node: &Value, depth: usize, lines: &mut Vec<String>) {
    let Some(kind) = node["type"].as_str() else {
        if let Some(text) = node.as_str() {
            lines.push(format!("{}\"{text}\"", "  ".repeat(depth)));
        }
        return;
    };
    let props = &node["props"];
    let mut line = "  ".repeat(depth);
    if let Some(id) = handler_of(props) {
        line.push_str(&format!("#{id} "));
    }
    line.push_str(kind);
    if let Some(label) = props["label"].as_str() {
        line.push_str(&format!(" \"{label}\""));
    }
    match kind {
        "TextField" | "NumberField" | "DateField" | "Select" | "Checkbox" => {
            line.push_str(&format!(" = {}", props["value"]));
        }
        "Table" => {
            let rows = props["rows"].as_array().map_or(0, Vec::len);
            let columns: Vec<&str> = props["columns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            line.push_str(&format!(" {rows} rows: {}", columns.join(" | ")));
        }
        _ => {}
    }
    if props.get("onPress").is_some() {
        line.push_str(" (pressable)");
    }
    lines.push(line);
    for child in node["children"].as_array().into_iter().flatten() {
        lines_of(child, depth + 1, lines);
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn check_fork(
        &mut self,
        page: &PageId,
        block: &BlockId,
        entry: &str,
        files: &BTreeMap<String, String>,
        bindings: &BTreeMap<String, BlockId>,
    ) -> Result<Workspace<MemoryStore>, Error> {
        let app = Document::App(block.clone());
        let mut copy = self.app_doc(block)?.fork();
        copy.put(ROOT, ENTRY, entry)?;
        put_files(&mut copy, &ROOT, files)?;
        put_connections(&mut copy, &ROOT, bindings)?;
        let mut documents = vec![(app, copy.save())];
        let area = self.area_of(page)?;
        let tables = self
            .app_tables(block)?
            .into_iter()
            .chain(bindings.values().cloned());
        let mut shown = vec![
            Document::Workspace,
            Document::Page(page.clone()),
            Document::Area(area),
        ];
        shown.extend(tables.map(Document::Table));
        for document in shown {
            let bytes = self.doc(&document)?.save();
            documents.push((document, bytes));
        }
        let mut fork = Workspace::open(MemoryStore::holding(documents))?;
        fork.set_app_runtime(self.app_runtime()?);
        Ok(fork)
    }

    pub(crate) fn end_checks(&mut self, block: &BlockId) {
        self.checks.retain(|(_, known), _| known != block);
    }

    pub(crate) fn admit_check(&mut self, key: (String, BlockId), mut session: AppCheck) {
        self.end_unlive_checks();
        self.checks.remove(&key);
        while self.checks.len() >= MAX_CHECK_SESSIONS {
            let Some(oldest) = self
                .checks
                .iter()
                .min_by_key(|(_, check)| check.opened)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.checks.remove(&oldest);
        }
        session.opened = self
            .checks
            .values()
            .map(|check| check.opened)
            .max()
            .map_or(0, |last| last + 1);
        self.checks.insert(key, session);
    }

    pub(crate) fn end_unlive_checks(&mut self) {
        let keys: Vec<(String, BlockId)> = self.checks.keys().cloned().collect();
        for key in keys {
            if !matches!(self.live_agent_grant(&key.0), Ok(Some(_))) {
                self.checks.remove(&key);
            }
        }
    }
}
