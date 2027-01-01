use std::{cmp::Reverse, collections::BTreeMap};

use liquid_app_runtime::{AppError, AppWorker, Host, MAX_CSS_EFFECTS};
use serde_json::{Value, json};

use crate::Error;
use crate::address_kind::{LONGEST_ADDRESS, is_web_address};
use crate::app_copy::{AppCopy, CopySource, ON_COPY, error_text};
use crate::app_font::FontReport;

const VIEW: u64 = 1;
const REHEARSAL: u64 = 2;
pub(crate) const MAX_LAYOUTS: usize = 8;
pub(crate) const ENDLESS: &str = "the App runs an action again after every change of its data; run it from an event, or give useEffect its dependencies";
const MAX_NOTES: usize = 40;
const MAX_POINTED: usize = 32;

pub(crate) struct AppCheck {
    copy: AppCopy,
    worker: Option<AppWorker>,
    built: bool,
    growth: String,
    declaration: Value,
    tree: Value,
    presses: usize,
    errors: Vec<String>,
    notes: Vec<String>,
    reading: Vec<String>,
    heard: u64,
    refreshed: usize,
    places: (usize, usize),
}

impl AppCheck {
    pub(crate) fn open(source: CopySource) -> Result<Self, Error> {
        let mut check = Self::on(source.clone().open()?);
        if let Err(message) = check.start(source) {
            check.errors.push(message);
        }
        Ok(check)
    }

    fn on(copy: AppCopy) -> Self {
        Self {
            copy,
            worker: None,
            built: false,
            growth: "Skipped: the App did not open".into(),
            declaration: Value::Null,
            tree: Value::Null,
            presses: 0,
            errors: Vec::new(),
            notes: Vec::new(),
            reading: Vec::new(),
            heard: 0,
            refreshed: 0,
            places: (0, 0),
        }
    }

    fn start(&mut self, source: CopySource) -> Result<(), String> {
        let (runtime, app) = self.copy.runtime_and_app().map_err(error_text)?;
        let (mut worker, report) = runtime
            .load(&app.entry, app.files.source())
            .map_err(error_text)?;
        self.built = true;
        self.declaration = report.declaration;
        self.notes = report.notes;
        self.copy
            .reconcile(self.declaration.clone())
            .map_err(error_text)?;
        let tree = worker.open_view(VIEW, self);
        self.worker = Some(worker);
        self.tree = tree.map_err(|error| error.message().to_owned())?;
        let fonts = FontReport::of(&app.files, &self.tree["css"]["fonts"]);
        self.errors.extend(fonts.errors);
        self.notes.extend(fonts.notes);
        self.note(&self.tree["css"].clone());
        self.exercise();
        self.rehearse(&source);
        self.review();
        self.growth = if app.connections.is_empty() {
            "Skipped: no connected Tables".into()
        } else if self.errors.is_empty() {
            liquid_app_runtime::at_most(std::time::Duration::from_secs(3), || {
                self.try_growth(source)
            })
            .unwrap_or_else(|error| format!("Skipped: {error}"))
        } else {
            "Skipped: fix the current errors first".into()
        };
        Ok(())
    }

    fn try_growth(&self, source: CopySource) -> Result<String, String> {
        let mut copy = source.open().map_err(error_text)?;
        let (runtime, app) = copy.runtime_and_app().map_err(error_text)?;
        let (mut worker, _) = runtime
            .load(&app.entry, app.files.source())
            .map_err(error_text)?;
        copy.reconcile(self.declaration.clone())
            .map_err(error_text)?;
        let mut results = Vec::new();
        for rows in [450, 2000] {
            copy.growth = Some(crate::app_run::Growth {
                target: rows,
                ..Default::default()
            });
            let result = worker.open_view(REHEARSAL, &mut copy);
            worker.close_view(REHEARSAL);
            if let Err(error) = result {
                results.push(format!("{rows} rows: {}", error.message()));
                break;
            }
            if copy
                .growth
                .as_ref()
                .is_some_and(|growth| !growth.originals.is_empty())
            {
                results.push(format!("{rows} rows: opened"));
            } else {
                results.push(format!(
                    "{rows} rows: skipped, no additional connected rows listed"
                ));
            }
        }
        Ok(results.join("; "))
    }

    fn rehearse(&mut self, source: &CopySource) {
        let timers = match self.tree["css"]["timers"].as_array() {
            Some(timers) if !timers.is_empty() => timers.clone(),
            _ => return,
        };
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        let copy = source.clone().open().and_then(|mut copy| {
            copy.reconcile(self.declaration.clone())?;
            Ok(copy)
        });
        match copy {
            Ok(copy) => {
                let mut other = Self::on(copy);
                other.fire(&mut worker, &timers);
                worker.close_view(REHEARSAL);
                other.errors.iter().for_each(|error| self.fault(error));
                self.note(&json!({"notes": other.notes}));
            }
            Err(error) => self.fault(&error_text(error)),
        }
        self.worker = Some(worker);
    }

    fn fire(&mut self, worker: &mut AppWorker, timers: &[Value]) {
        let opened = worker.open_view(REHEARSAL, self);
        self.render(opened);
        self.show(worker, REHEARSAL);
        for timer in timers {
            let handler = timer[0].as_u64().unwrap_or(0);
            let fired = worker.view_event(REHEARSAL, handler, Value::Null, self);
            self.render(fired);
        }
        self.lay_out(worker, REHEARSAL);
        self.follow(worker, REHEARSAL);
    }

    fn show(&mut self, worker: &mut AppWorker, view: u64) {
        let version = &self.tree["css"]["version"];
        let message = json!({"op": "style", "version": version, "around": {}});
        let shown = worker.view_event(view, 0, message, self);
        self.render(shown);
        self.lay_out(worker, view);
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
        self.show(&mut worker, VIEW);
        let nodes: Vec<usize> = (0..count_nodes(&self.tree)).collect();
        let version = self.tree["css"]["version"].clone();
        let frames = canvases(&self.tree);
        let around = |changed: Value| json!({"op": "style", "version": version, "around": changed});
        let all = json!({"dark": true, "width": 340, "hover": nodes, "active": nodes, "everywhere": true});
        let mut fine = self.ask(&mut worker, around(all));
        if self.tree["css"]["crowded"] == true {
            let places = pointed(&self.tree);
            let (all, mut tried) = (places.len(), 0);
            for place in places.into_iter().take(MAX_POINTED) {
                if !fine {
                    break;
                }
                tried += 1;
                let here = json!({"dark": true, "width": 340, "hover": place, "active": place});
                fine = self.ask(&mut worker, around(here));
            }
            if all - tried > self.places.1 - self.places.0 {
                self.places = (tried, all);
            }
        }
        fine = fine && self.ask(&mut worker, around(json!({})));
        for canvas in frames {
            let frame = json!({"time": 0, "dt": 0, "width": 300, "height": 150});
            let message = json!({"op": "frame", "canvas": canvas, "frame": frame});
            fine = fine && self.ask(&mut worker, message);
        }
        self.follow(&mut worker, VIEW);
        self.worker = Some(worker);
    }

    fn ask(&mut self, worker: &mut AppWorker, message: Value) -> bool {
        let answer = worker.view_event(VIEW, 0, message, self);
        let fine = answer.is_ok();
        self.render(answer);
        fine
    }

    pub(crate) fn press(&mut self, handler: u64, value: Option<String>) -> Result<(), Error> {
        let value = typed(element_kind(&self.tree, handler), value)?;
        let mut worker = self
            .worker
            .take()
            .ok_or_else(|| Error::App("the check shows no UI to press".into()))?;
        self.presses += 1;
        let result = worker.view_event(VIEW, handler, value, self);
        self.render(result);
        self.follow(&mut worker, VIEW);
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
            Err(error) => {
                self.fault(error.message());
                Vec::new()
            }
        };
        self.worker = Some(worker);
    }

    pub(crate) fn report(&self) -> Value {
        json!({
            "built": self.built,
            "growth": self.growth,
            "errors": self.errors,
            "notes": self.notes.iter().chain(&self.reading).cloned().chain(dead_link_note(&self.tree)).chain(untried_note(self.places)).collect::<Vec<_>>(),
            "declaration": self.declaration,
            "ui": text_list(&self.tree),
            "presses": self.presses,
            "actions": self.copy.actions,
            "on": ON_COPY,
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

    fn note(&mut self, css: &Value) {
        let notes = css["notes"].as_array().into_iter().flatten();
        for note in notes.filter_map(Value::as_str) {
            if self.notes.len() < MAX_NOTES && !self.notes.iter().any(|held| held == note) {
                self.notes.push(note.to_owned());
            }
        }
    }

    fn hear(&mut self, css: &Value) {
        self.note(css);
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

    fn follow(&mut self, worker: &mut AppWorker, view: u64) {
        for _ in 0..MAX_LAYOUTS {
            if self.refreshed == self.copy.actions {
                return;
            }
            self.refreshed = self.copy.actions;
            for (slot, (name, args)) in self.copy.watched.clone() {
                let pushed = match self.copy.query(&name, args) {
                    Ok(value) => worker.view_push(view, slot, value, self),
                    Err(error) => {
                        self.fault(error.message());
                        worker.view_fail(view, slot, error.message(), self)
                    }
                };
                self.render(pushed);
            }
            self.lay_out(worker, view);
        }
        self.fault(ENDLESS);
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

type Kinds<'t> = BTreeMap<(&'t str, &'t str), usize>;

#[derive(Default)]
struct Pointed<'t> {
    way: String,
    ids: Vec<u64>,
    found: BTreeMap<String, Vec<(Kinds<'t>, Vec<u64>)>>,
}

impl<'t> Pointed<'t> {
    fn visit(&mut self, node: &'t Value) -> Kinds<'t> {
        let (length, depth) = (self.way.len(), self.ids.len());
        let kind = node["type"].as_str().unwrap_or_default();
        let class = node["props"]["className"].as_str().unwrap_or_default();
        self.way
            .push_str(&format!("{kind}\"{class}\"{}", node["s"]));
        self.ids.extend(node["id"].as_u64());
        let mut inside = Kinds::new();
        for child in children(node).filter(|child| child.is_object()) {
            for (kind, count) in self.visit(child) {
                *inside.entry(kind).or_default() += count;
            }
        }
        if node["d"].is_u64() {
            self.add(&inside);
        }
        self.way.truncate(length);
        self.ids.truncate(depth);
        *inside.entry((kind, class)).or_default() += 1;
        inside
    }

    fn add(&mut self, inside: &Kinds<'t>) {
        let holds = |more: &Kinds, less: &Kinds| {
            less.iter()
                .all(|(kind, count)| more.get(kind).is_some_and(|more| more >= count))
        };
        let alike = self.found.entry(self.way.clone()).or_default();
        if !alike.iter().any(|(held, _)| holds(held, inside)) {
            alike.retain(|(held, _)| !holds(inside, held));
            alike.push((inside.clone(), self.ids.clone()));
        }
    }
}

fn pointed(tree: &Value) -> Vec<Vec<u64>> {
    let mut pointed = Pointed::default();
    pointed.visit(tree);
    let mut found: Vec<_> = pointed.found.into_values().flatten().collect();
    found.sort_by_key(|(inside, _)| Reverse(inside.values().sum::<usize>()));
    found.into_iter().map(|(_, ids)| ids).collect()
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

fn dead_links(node: &Value) -> Vec<&str> {
    let opens = |address: &str| {
        let short = address.len() <= LONGEST_ADDRESS;
        address.starts_with('#')
            || crate::app::row_link(address).is_some()
            || short && is_web_address(address.trim_start())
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
        "{} <a href> of this App open nothing, for example {first}; use a whole address with https:// of at most {LONGEST_ADDRESS} characters, \"row:alias/id\" for the Page of a connected row, or \"#id\" for a place in the App",
        found.len()
    ))
}

fn untried_note((tried, places): (usize, usize)) -> Option<String> {
    (tried < places).then(|| format!(
        "this check tried the pointer on {tried} of {places} kinds of places that react to it; where an untried one leads to more than {MAX_CSS_EFFECTS} elements with filter, backdrop-filter, mix-blend-mode or mask-image, the App shows an error instead of its view"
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
