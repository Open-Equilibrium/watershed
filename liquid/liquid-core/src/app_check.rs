use std::collections::BTreeMap;

use automerge::ROOT;
use automerge::transaction::Transactable;
use liquid_app_runtime::{AppError, AppWorker, Host};
use serde_json::{Value, json};

use crate::app::{ENTRY, put_connections, put_files};
use crate::app_copy::{AppCopy, error_text};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{BlockId, Document, Error, MemoryStore, PageId};

const VIEW: u64 = 1;
const REHEARSAL: u64 = 2;
const MAX_LAYOUTS: usize = 8;

pub const MAX_CHECK_SESSIONS: usize = 8;

pub(crate) struct AppCheck {
    copy: AppCopy,
    opened: u64,
    worker: Option<AppWorker>,
    built: bool,
    declaration: Value,
    tree: Value,
    presses: usize,
    errors: Vec<String>,
    notes: Vec<String>,
    reading: Vec<String>,
    heard: u64,
}

impl AppCheck {
    pub(crate) fn open(copy: AppCopy) -> Self {
        let mut check = Self {
            copy,
            opened: 0,
            worker: None,
            built: false,
            declaration: Value::Null,
            tree: Value::Null,
            presses: 0,
            errors: Vec::new(),
            notes: Vec::new(),
            reading: Vec::new(),
            heard: 0,
        };
        if let Err(message) = check.start() {
            check.errors.push(message);
        }
        check
    }

    fn start(&mut self) -> Result<(), String> {
        let (runtime, app) = self.copy.runtime_and_app().map_err(error_text)?;
        let (mut worker, raw) = runtime
            .load(&app.entry, app.files.clone())
            .map_err(error_text)?;
        self.built = true;
        self.declaration = raw;
        self.copy
            .reconcile(self.declaration.clone())
            .map_err(error_text)?;
        let tree = worker.open_view(VIEW, self);
        self.worker = Some(worker);
        self.tree = tree.map_err(|error| error.message().to_owned())?;
        let fonts = runtime.font_report(&app, &self.tree["css"]["fonts"]);
        self.errors.extend(fonts.errors);
        self.notes = fonts.notes;
        self.exercise();
        self.rehearse();
        self.review();
        Ok(())
    }

    fn rehearse(&mut self) {
        let timers = match self.tree["css"]["timers"].as_array() {
            Some(timers) if !timers.is_empty() => timers.clone(),
            _ => return,
        };
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        let (shown, actions) = (self.tree.clone(), self.copy.actions);
        let heard = std::mem::take(&mut self.heard);
        let opened = worker.open_view(REHEARSAL, self);
        self.render(opened);
        self.lay_out(&mut worker, REHEARSAL);
        for timer in timers {
            let handler = timer[0].as_u64().unwrap_or(0);
            let fired = worker.view_event(REHEARSAL, handler, Value::Null, self);
            self.render(fired);
        }
        self.lay_out(&mut worker, REHEARSAL);
        worker.close_view(REHEARSAL);
        (self.tree, self.heard, self.copy.actions) = (shown, heard, actions);
        self.worker = Some(worker);
    }

    fn lay_out(&mut self, worker: &mut AppWorker, view: u64) {
        for _ in 0..MAX_LAYOUTS {
            let state = &self.tree["css"];
            let boxes: Vec<Value> = refs(&self.tree)
                .into_iter()
                .map(|id| json!([vec![id], [0, 0, 300, 150].repeat(6)].concat()))
                .collect();
            if state["wait"] != true && boxes.is_empty() {
                return;
            }
            let (render, wait) = (state["render"].clone(), state["wait"] == true);
            let message =
                json!({"op": "measure", "render": render, "ran": self.heard, "boxes": boxes});
            let measured = worker.view_event(view, 0, message, self);
            self.render(measured);
            if !wait {
                return;
            }
        }
    }

    fn exercise(&mut self) {
        if self.tree["css"].is_null() {
            return;
        }
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        self.lay_out(&mut worker, VIEW);
        let nodes: Vec<usize> = (0..count_nodes(&self.tree)).collect();
        let version = self.tree["css"]["version"].clone();
        let around = |changed: Value| json!({"op": "style", "version": version, "around": changed});
        let frames = canvases(&self.tree).into_iter().map(|canvas| {
            let frame = json!({"time": 0, "dt": 0, "width": 300, "height": 150});
            json!({"op": "frame", "canvas": canvas, "frame": frame})
        });
        let styles = [
            around(json!({"dark": true, "width": 340, "hover": nodes, "active": nodes})),
            around(json!({})),
        ];
        for message in styles.into_iter().chain(frames) {
            let answer = worker.view_event(VIEW, 0, message, self);
            let failed = answer.is_err();
            self.render(answer);
            if failed {
                break;
            }
        }
        self.worker = Some(worker);
    }

    pub(crate) fn press(&mut self, handler: u64, value: Option<String>) -> Result<(), Error> {
        let value = typed(element_kind(&self.tree, handler), value)?;
        let mut worker = self
            .worker
            .take()
            .ok_or_else(|| Error::App("the check shows no UI to press".into()))?;
        self.presses += 1;
        let actions = self.copy.actions;
        let result = worker.view_event(VIEW, handler, value, self);
        self.render(result);
        if self.copy.actions != actions {
            self.refresh(&mut worker);
        }
        self.worker = Some(worker);
        self.exercise();
        self.review();
        Ok(())
    }

    fn review(&mut self) {
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        self.reading = match worker.review(VIEW, self) {
            Ok(found) => {
                for error in found.errors {
                    self.fault(&error);
                }
                found.notes
            }
            Err(_) => Vec::new(),
        };
        self.worker = Some(worker);
    }

    pub(crate) fn report(&self) -> Value {
        json!({
            "built": self.built,
            "errors": self.errors,
            "notes": self.notes.iter().chain(&self.reading).cloned().chain(dead_link_note(&self.tree)).collect::<Vec<_>>(),
            "declaration": self.declaration,
            "ui": text_list(&self.tree),
            "presses": self.presses,
            "actions": self.copy.actions,
        })
    }

    pub(crate) fn passed(&self) -> Result<(usize, usize), Vec<String>> {
        if self.errors.is_empty() {
            Ok((self.copy.actions, self.presses))
        } else {
            Err(self.errors.clone())
        }
    }
}

fn same_fault(held: &str, message: &str) -> bool {
    fn parts(text: &str) -> Option<(&str, &str)> {
        let column = text.match_indices(':').nth(1)?.0;
        let (place, said) = (&text[..column], &text[column + 1..]);
        let said = said.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':' || c == ' ');
        Some((place, said.strip_prefix("Error: ").unwrap_or(said)))
    }
    held == message || parts(held).is_some_and(|held| parts(message) == Some(held))
}

impl AppCheck {
    fn render(&mut self, result: Result<Value, AppError>) {
        match result {
            Ok(answer) if answer["type"] == "same" => {}
            Ok(mut answer) => {
                self.hear(&answer["css"]);
                if answer["type"] != "frame" {
                    self.tree = answer;
                } else if answer["tree"].is_object() {
                    self.tree = answer["tree"].take();
                } else {
                    for name in ["timers", "render", "wait"] {
                        self.tree["css"][name] = answer["css"][name].take();
                    }
                }
            }
            Err(error) => self.fault(error.message()),
        }
    }

    fn hear(&mut self, css: &Value) {
        for ask in css["asks"].as_array().into_iter().flatten() {
            let turn = ask[0].as_u64().unwrap_or(0);
            if turn > self.heard {
                self.heard = turn;
                if ask[2] == "failed" {
                    self.fault(ask[3].as_str().unwrap_or_default());
                }
            }
        }
    }

    fn fault(&mut self, message: &str) {
        if !self.errors.iter().any(|held| same_fault(held, message)) {
            self.errors.push(message.to_owned());
        }
    }

    fn refresh(&mut self, worker: &mut AppWorker) {
        for (slot, (name, args)) in self.copy.watched.clone() {
            let pushed = match self.copy.query(&name, args) {
                Ok(value) => worker.view_push(VIEW, slot, value, self),
                Err(error) => {
                    self.fault(error.message());
                    worker.view_fail(VIEW, slot, error.message(), self)
                }
            };
            self.render(pushed);
        }
    }
}

impl Host for AppCheck {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        let outcome = self.copy.request(request);
        if let Err(error) = &outcome {
            self.fault(error.message());
        }
        outcome
    }
}

fn typed(kind: Option<&str>, value: Option<String>) -> Result<Value, Error> {
    let Some(text) = value else {
        return Ok(Value::Null);
    };
    let wrong = |_| Error::App(format!("{text} is not true or false"));
    Ok(match kind {
        Some("Key") => json!({"key": text}),
        Some("Tick") => json!({"checked": text.parse::<bool>().map_err(wrong)?}),
        _ => json!(text),
    })
}

fn handlers(props: &Value) -> impl Iterator<Item = (&str, u64)> {
    let props = props.as_object().into_iter().flatten();
    props.filter_map(|(name, prop)| Some((name.as_str(), prop.get("handler")?.as_u64()?)))
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node["children"].as_array().into_iter().flatten()
}

fn count_nodes(node: &Value) -> usize {
    usize::from(node["id"].is_u64()) + children(node).map(count_nodes).sum::<usize>()
}

fn canvases(node: &Value) -> Vec<u64> {
    let own = node["props"]["draw"]["canvas"].as_u64();
    own.into_iter()
        .chain(children(node).flat_map(canvases))
        .collect()
}

fn refs(node: &Value) -> Vec<u64> {
    let own = node["props"]["ref"].as_u64();
    own.into_iter()
        .chain(children(node).flat_map(refs))
        .collect()
}

const LONGEST_ADDRESS: usize = 2048;

fn dead_links(node: &Value) -> Vec<&str> {
    let opens = |address: &str| {
        let scheme = address.trim_start().to_ascii_lowercase();
        let web = scheme.starts_with("https://") || scheme.starts_with("http://");
        address.starts_with('#') || web && address.len() <= LONGEST_ADDRESS
    };
    let own = node["props"]["href"].as_str();
    own.into_iter()
        .filter(|address| node["type"] == "a" && !opens(address))
        .chain(children(node).flat_map(dead_links))
        .collect()
}

fn dead_link_note(tree: &Value) -> Option<String> {
    let found = dead_links(tree);
    let first = found.first()?.chars().take(80).collect::<String>();
    Some(format!(
        "{} <a href> of this App open nothing, for example {first}; use a whole address with https:// of at most {LONGEST_ADDRESS} characters, or \"#id\" for a place in the App",
        found.len()
    ))
}

fn element_kind(tree: &Value, handler: u64) -> Option<&str> {
    let kind = tree["type"].as_str();
    let held = handlers(&tree["props"]).find(|(_, id)| *id == handler);
    if let (Some(_), Some((name, _))) = (kind, held) {
        if name.starts_with("onKey") {
            return Some("Key");
        }
        return match tree["props"]["type"].as_str() {
            Some("checkbox" | "radio") => Some("Tick"),
            _ => kind,
        };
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
        if let Some(text) = words(node) {
            lines.push(format!("{}\"{text}\"", "  ".repeat(depth)));
        }
        return;
    };
    element_lines(node, kind, depth, lines);
}

fn words(node: &Value) -> Option<String> {
    match node {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn speak(run: &mut String, depth: usize, lines: &mut Vec<String>) {
    if !run.is_empty() {
        lines.push(format!("{}\"{run}\"", "  ".repeat(depth)));
        run.clear();
    }
}

fn element_lines(node: &Value, kind: &str, depth: usize, lines: &mut Vec<String>) {
    let props = &node["props"];
    let named = ["aria-label", "alt", "title", "placeholder"];
    let name = named.iter().find_map(|name| props[*name].as_str());
    let events: Vec<String> = handlers(props)
        .map(|(name, id)| format!("{name} #{id}"))
        .collect();
    let silent = !children(node).any(|child| words(child).is_some());
    let field = matches!(kind, "input" | "textarea" | "select");
    let plain = name.is_none() && events.is_empty() && !field && silent && props["href"].is_null();
    let hidden = props["aria-hidden"] == "true" || props["aria-hidden"] == true;
    if hidden || matches!(kind, "defs" | "br") || (kind == "canvas" && plain) {
        return;
    }
    let mut inner = depth;
    if !plain && !(kind.starts_with(':') || (matches!(kind, "span" | "text") && events.is_empty()))
    {
        let mut line = format!("{}{kind}", "  ".repeat(depth));
        if let Some(name) = name {
            line.push_str(&format!(" \"{name}\""));
        }
        let value = props.get("value").or(props.get("checked"));
        if let Some(value) = value.filter(|value| **value != "") {
            line.push_str(&format!(" = {value}"));
        }
        if let Some(address) = props["href"].as_str() {
            line.push_str(&format!(" -> {address}"));
        }
        if props["disabled"] == true {
            line.push_str(" (disabled)");
        }
        if !events.is_empty() {
            line.push_str(&format!(" ({})", events.join(", ")));
        }
        lines.push(line);
        inner += 1;
    }
    if kind == "svg" && name.is_some() {
        return;
    }
    let mut run = String::new();
    for child in children(node) {
        if let Some(text) = words(child) {
            run.push_str(&text);
            continue;
        }
        speak(&mut run, inner, lines);
        lines_of(child, inner, lines);
    }
    speak(&mut run, inner, lines);
    if let Some(timers) = node["css"]["timers"].as_array() {
        lines.extend(timers.iter().map(|timer| {
            let often = if timer[2].is_null() { "every" } else { "after" };
            format!("timer #{} {often} {} ms", timer[0], timer[1])
        }));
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

    pub(crate) fn end_thread_checks(&mut self, thread: &str) {
        self.checks.retain(|(known, _), _| known != thread);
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
