use crate::{
    AppError, AppErrorKind, MAX_CSS_NOTES, MAX_FILE_BYTES, MAX_VIEW_NODES,
    asks::Asks,
    canvas::Canvas,
    contrast,
    css::parts::is_part,
    css::{Moves, Surroundings, page},
    draws::Draws,
    engine::Engine,
    error::run,
    labels,
    look::Look,
    tree, written,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::Rc,
    time::Instant,
};

const CONTROL: u64 = 0;
const PAGES: usize = 8;
const HELD: usize = 16;
const TURNS: usize = 100;

struct Page {
    version: u64,
    turn: u64,
    places: Vec<Option<u32>>,
}

pub struct View {
    engine: Engine,
    look: Rc<Look>,
    around: Surroundings,
    raw: Value,
    version: u64,
    turn: Value,
    canvas: Canvas,
    moved: bool,
    pages: VecDeque<Page>,
    rendered: u64,
    wait: bool,
    timers: Value,
    notes: Vec<Value>,
    asks: Asks,
    draws: Draws,
    themes: Value,
    animate: Value,
    window: Value,
    beat: Value,
    noted: Option<String>,
    broken: Option<AppError>,
    news: bool,
    heard: Value,
    held: VecDeque<Value>,
    read: Value,
    placed: bool,
    moves: Moves,
    began: Instant,
    page: bool,
    dressed: bool,
}

fn places(node: &Value, next: &mut u32, made: &mut Vec<Option<u32>>) {
    made.push(Some(*next));
    *next += 1;
    let children = node["children"].as_array().into_iter().flatten();
    let elements = children.filter(|child| {
        let tag = child["type"].as_str();
        tag.is_some_and(|tag| !is_part(tag))
    });
    for child in elements {
        places(child, next, made);
    }
}

fn numbered(node: &mut Value, next: &mut u32) {
    if node["type"].as_str().is_some_and(is_part) {
        return;
    }
    *next += 1;
    node["id"] = json!(*next);
    let children = node["children"].as_array_mut().into_iter().flatten();
    for child in children.filter(|child| child.is_object()) {
        numbered(child, next);
    }
}

impl View {
    pub fn open(
        engine: Engine,
        look: Rc<Look>,
        failed: Option<String>,
        page: bool,
    ) -> Result<(Self, Value), AppError> {
        let mut view = Self {
            engine,
            look,
            around: Surroundings::default(),
            raw: Value::Null,
            version: 0,
            turn: Value::Null,
            canvas: Canvas::default(),
            moved: false,
            pages: VecDeque::new(),
            rendered: 0,
            wait: false,
            timers: json!([]),
            notes: Vec::new(),
            asks: Asks::default(),
            draws: Draws::default(),
            themes: json!([[], []]),
            animate: json!(false),
            window: json!([]),
            beat: Value::Null,
            noted: None,
            broken: None,
            news: false,
            heard: Value::Null,
            held: VecDeque::new(),
            read: Value::Null,
            placed: false,
            moves: Moves::default(),
            began: Instant::now(),
            page,
            dressed: false,
        };
        view.canvas.plain = page;
        if let Some(message) = failed {
            view.told(message);
        }
        view.engine.mount()?;
        let tree = view.settled(false)?;
        Ok((view, tree))
    }

    pub fn render(&mut self, method: &str, args: Value) -> Result<Value, AppError> {
        self.engine.renew();
        if method == "dispatch" && args[0].as_u64() == Some(CONTROL) {
            return self.control(&args[1]);
        }
        if method == "dispatch" && args[1]["sent"].is_object() {
            return self.event(&args[0], &args[1]);
        }
        if method == "dispatch" {
            self.place()?;
        }
        let outcome = self.engine.act(method, &args);
        self.survive(outcome)?;
        self.settled(false)
    }

    pub fn review(&mut self, files: &BTreeMap<String, String>) -> Result<Value, AppError> {
        self.engine.renew();
        let written = written::elements(files);
        let asked = written
            .iter()
            .map(|element| json!([element.tag, element.known, element.named]));
        let told = self
            .engine
            .ask("audit", &json!([asked.collect::<Vec<_>>()]))?;
        let told = told.as_array().into_iter().flatten();
        let errors: Vec<String> = (written.iter().zip(told))
            .filter_map(|(element, told)| Some(format!("{}: {}", element.place, told.as_str()?)))
            .collect();
        let mut notes = labels::notes(&self.raw);
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            let around = Surroundings {
                dark,
                hover: BTreeSet::new(),
                active: BTreeSet::new(),
                ..self.around.clone()
            };
            let tree = self.look.styled(&self.raw, &around)?;
            notes.extend(contrast::note(&tree, theme, page(dark)));
        }
        Ok(json!({"errors": errors, "notes": notes}))
    }

    fn survive(&mut self, outcome: Result<Value, AppError>) -> Result<Value, AppError> {
        match outcome {
            Err(error) if error.kind() == AppErrorKind::Run => {
                let message = error.message().to_owned();
                if self.noted.as_ref() != Some(&message) {
                    self.told(message.clone());
                    self.noted = Some(message);
                    self.news = true;
                }
                Ok(Value::Null)
            }
            outcome => outcome,
        }
    }

    fn told(&mut self, message: String) {
        self.asks
            .push(vec![json!(0), json!("failed"), json!(message)]);
    }

    fn place(&mut self) -> Result<(), AppError> {
        if std::mem::replace(&mut self.placed, true) {
            return Ok(());
        }
        self.engine.ask("place", &json!([]))?;
        self.rest()
    }

    fn rest(&mut self) -> Result<(), AppError> {
        let nothing = json!([]);
        let mut turns = 0;
        loop {
            let noticed = self.engine.act("notify", &nothing);
            self.survive(noticed)?;
            match self.engine.act("settle", &nothing) {
                Ok(Value::Bool(true)) => turns += 1,
                Ok(_) => break,
                Err(error) => {
                    if error.kind() != AppErrorKind::Run
                        || self.engine.ask("broken", &nothing)? == Value::Bool(true)
                    {
                        return Err(error);
                    }
                    self.survive(Err(error))?;
                }
            }
            if turns > TURNS {
                return Err(run("the App sets state again after every render"));
            }
        }
        Ok(())
    }

    fn settle(&mut self) -> Result<Option<Value>, AppError> {
        self.rest()?;
        let mut news = self.engine.ask("take", &json!([]))?;
        self.rendered = news["turn"].as_u64().unwrap_or(0);
        self.wait = news["wait"] == true;
        self.moved |= news["moved"] == true;
        self.news |= news["timers"] != self.timers;
        self.timers = news["timers"].take();
        self.note(news["notes"].take());
        for (held, name) in [(&mut self.animate, "animate"), (&mut self.window, "window")] {
            self.news |= news[name] != *held;
            *held = news[name].take();
        }
        if news["read"][0] != self.read[0] {
            self.read = news["read"].take();
            self.engine.given.take();
            self.news = true;
        }
        for ask in news["asks"].as_array_mut().into_iter().flatten() {
            let Value::Array(mut ask) = ask.take() else {
                continue;
            };
            if ask.get(1).is_some_and(|what| what == "draw") {
                self.canvas.theme(self.around.screen());
                let checked = match ask.get_mut(4) {
                    Some(commands) => self.canvas.check(commands, &self.look),
                    None => Err(run("a <canvas> frame is not readable")),
                };
                let drawn = checked.and_then(|weight| self.draws.push(&mut ask, weight));
                if let Err(error) = drawn {
                    self.survive(Err(error))?;
                    continue;
                }
            } else {
                self.asks.push(ask);
            }
            self.news = true;
        }
        Ok(Some(news["tree"].take()).filter(Value::is_object))
    }

    fn settled(&mut self, demanded: bool) -> Result<Value, AppError> {
        let tree = self.settle()?;
        self.answer(tree, demanded)
    }

    fn answer(&mut self, tree: Option<Value>, demanded: bool) -> Result<Value, AppError> {
        let news = std::mem::take(&mut self.news);
        match (tree, &self.broken) {
            (Some(tree), _) => self.accept(tree),
            (None, Some(error)) => Err(error.clone()),
            (None, None) if news || demanded => Ok(
                json!({"type": "frame", "canvas": null, "draw": [], "tree": null, "css": self.state()}),
            ),
            (None, None) => Ok(json!({"type": "same"})),
        }
    }

    fn state(&mut self) -> Value {
        json!({
            "timers": self.timers, "asks": self.asks.send(), "draws": self.draws.send(), "heard": self.heard, "held": self.held,
            "render": self.rendered, "wait": self.wait, "animate": self.animate, "window": self.window, "beat": self.beat,
            "read": self.read, "notes": self.notes, "containers": self.around.containers,
        })
    }

    fn accept(&mut self, tree: Value) -> Result<Value, AppError> {
        let accepted = self.admit(tree);
        self.broken = accepted.as_ref().err().cloned();
        accepted
    }

    fn admit(&mut self, mut tree: Value) -> Result<Value, AppError> {
        tree["timers"] = self.timers.clone();
        tree::check(&tree)?;
        tree.as_object_mut().map(|tree| tree.remove("timers"));
        self.look.embed(&mut tree)?;
        let mut page = Page {
            version: self.version + 1,
            turn: self.rendered,
            places: Vec::with_capacity(MAX_VIEW_NODES),
        };
        page.places.push(None);
        places(&tree, &mut 0, &mut page.places);
        let before = self.pages.back();
        if self.moved || before.is_some_and(|before| before.places != page.places) {
            let around = std::mem::take(&mut self.around);
            self.around = self.carried(around, before, &page)?;
        }
        self.version += 1;
        self.moved = false;
        self.pages.push_back(page);
        if self.pages.len() > PAGES {
            self.pages.pop_front();
        }
        self.raw = tree;
        self.styled()
    }

    fn page(&self, version: &Value) -> Option<&Page> {
        let version = version.as_u64()?;
        self.pages.iter().find(|page| page.version == version)
    }

    fn carried(
        &self,
        mut around: Surroundings,
        from: Option<&Page>,
        to: &Page,
    ) -> Result<Surroundings, AppError> {
        let held: Vec<u32> = (around.hover.iter().chain(&around.active))
            .chain(&around.focus)
            .chain(around.containers.keys())
            .copied()
            .collect();
        let place = |id: &u32| from.and_then(|page| *page.places.get(*id as usize)?);
        let mut found = Value::Null;
        if let Some(from) = from.filter(|_| !held.is_empty()) {
            let targets: Vec<Option<u32>> = held.iter().map(place).collect();
            found = self.engine.ask("find", &json!([from.turn, targets]))?;
        }
        let now = |id: &u32| {
            if *id == 0 {
                return Some(0);
            }
            let known = from.map_or(0, |from| from.places.len());
            if *id as usize >= known {
                return (known == to.places.len()).then_some(*id);
            }
            let at = held.iter().position(|held| held == id)?;
            let place = Some(u32::try_from(found[at].as_u64()?).ok()?);
            let at = to.places.iter().position(|held| *held == place)?;
            u32::try_from(at).ok()
        };
        around.hover = around.hover.iter().filter_map(now).collect();
        around.active = around.active.iter().filter_map(now).collect();
        around.focus = around.focus.as_ref().and_then(now);
        let containers = std::mem::take(&mut around.containers).into_iter();
        around.containers = containers
            .filter_map(|(id, size)| Some((now(&id)?, size)))
            .collect();
        Ok(around)
    }

    fn note(&mut self, mut notes: Value) {
        for note in notes.as_array_mut().into_iter().flatten() {
            if self.notes.len() < MAX_CSS_NOTES && !self.notes.contains(note) {
                self.notes.push(note.take());
            }
        }
    }

    fn bare(&mut self) -> Value {
        let mut tree = self.raw.clone();
        numbered(&mut tree, &mut 0);
        let sheets = match std::mem::replace(&mut self.dressed, true) {
            true => Value::Null,
            false => json!(self.look.sheets),
        };
        tree["css"] = json!({
            "version": self.version, "turn": self.turn, "styles": [], "sheets": sheets,
        });
        for (name, value) in self.state().as_object().into_iter().flatten() {
            tree["css"][name] = value.clone();
        }
        tree
    }

    fn styled(&mut self) -> Result<Value, AppError> {
        if self.page {
            return Ok(self.bare());
        }
        let now = self.began.elapsed().as_secs_f64();
        let moves = Some((&mut self.moves, now));
        let mut tree = self.look.moved(&self.raw, &self.around, moves)?;
        self.note(tree["css"]["notes"].take());
        let themes = tree["css"]["canvases"].take();
        if themes != self.themes {
            self.engine.ask("themed", &json!([themes]))?;
            self.themes = themes;
        }
        let around = &self.around;
        let known = json!({
            "version": self.version, "turn": self.turn, "width": around.width,
            "height": around.height, "dark": around.dark, "reduced": around.reduced,
        });
        for part in [known, self.state()] {
            for (name, value) in part.as_object().into_iter().flatten() {
                tree["css"][name] = value.clone();
            }
        }
        Ok(tree)
    }

    fn control(&mut self, message: &Value) -> Result<Value, AppError> {
        if let Some(ran) = message["ran"].as_u64() {
            self.asks.ran(ran);
        }
        if let Some(drew) = message["drew"].as_u64() {
            self.draws.drew(drew);
        }
        match message["op"].as_str() {
            Some("style") => self.surround(message),
            Some("frame") => self.frame(message),
            Some("animate") => {
                self.place()?;
                self.beat = message["beat"].clone();
                let ran = self.engine.act("animate", &json!([]));
                self.survive(ran)?;
                self.settled(true)
            }
            Some("event") => self.event(&Value::Null, message),
            Some("whole") => {
                self.dressed = false;
                let mut tree = match self.settle()? {
                    Some(tree) => self.accept(tree)?,
                    None => self.bare(),
                };
                tree["css"]["whole"] = json!(true);
                Ok(tree)
            }
            Some("read") => self.received(message),
            Some("measure") => {
                let measured = json!([message["render"], message["boxes"]]);
                self.engine.act("measured", &measured)?;
                self.settled(false)
            }
            _ => Err(run("the view has no handler 0")),
        }
    }

    fn received(&mut self, message: &Value) -> Result<Value, AppError> {
        if self.read.is_null() || message["read"] != self.read {
            return self.answer(None, false);
        }
        let data = message["data"].as_str();
        let part = data.and_then(|data| STANDARD.decode(data).ok());
        let mut fine = false;
        if let Some(part) = part {
            let mut given = self.engine.given.borrow_mut();
            fine = given.len() + part.len() <= MAX_FILE_BYTES;
            if fine {
                given.extend(part);
            }
            if fine && message["more"] == true {
                self.read[2] = json!(given.len());
                self.news = true;
            }
        }
        if !fine || message["more"] != true {
            let handed = self.engine.act("received", &json!([fine]));
            self.survive(handed)?;
        }
        self.settled(false)
    }

    fn surround(&mut self, message: &Value) -> Result<Value, AppError> {
        let around = serde_json::from_value(message["around"].clone());
        let mut around: Surroundings =
            around.map_err(|error| run(format!("the App view's surroundings: {error}")))?;
        if let Some(page) = self.pages.back()
            && message["version"].as_u64() != Some(page.version)
        {
            around = self.carried(around, self.page(&message["version"]), page)?;
        }
        self.around = around;
        self.turn = message["turn"].clone();
        let Surroundings {
            width,
            height,
            ratio,
            ..
        } = self.around;
        let seen = json!([{"width": width, "height": height, "ratio": ratio}]);
        let seen = self.engine.act("seen", &seen);
        if self.survive(seen)? == json!(true) {
            self.engine.mount()?;
        }
        if !std::mem::replace(&mut self.placed, true) {
            self.engine.ask("place", &json!([]))?;
        }
        match (self.settle()?, &self.broken) {
            (Some(tree), _) => self.accept(tree),
            (None, Some(error)) => Err(error.clone()),
            (None, None) => self.styled(),
        }
    }

    fn frame(&mut self, message: &Value) -> Result<Value, AppError> {
        if let Some(error) = &self.broken {
            return Err(error.clone());
        }
        let draw = self.drawn(message);
        self.broken = draw.as_ref().err().cloned();
        let draw = draw?;
        if draw.is_null() {
            return self.settled(false);
        }
        let tree = match self.settle()? {
            Some(tree) => self.accept(tree)?,
            None => Value::Null,
        };
        Ok(json!({
            "type": "frame", "canvas": message["canvas"], "turn": message["turn"],
            "draw": draw, "tree": tree, "css": self.state(),
        }))
    }

    fn drawn(&mut self, message: &Value) -> Result<Value, AppError> {
        let mut info = message["frame"].clone();
        if !info.is_object() {
            return Err(run("a frame names its canvas and its size"));
        }
        info["dark"] = json!(self.around.dark);
        info["reduced"] = json!(self.around.reduced);
        let asked = json!([message["canvas"], info]);
        let mut draw = self.engine.act("frame", &asked)?;
        if !draw.is_null() {
            self.canvas.theme(self.around.screen());
            self.canvas.check(&mut draw, &self.look)?;
        }
        Ok(draw)
    }

    fn event(&mut self, handler: &Value, value: &Value) -> Result<Value, AppError> {
        self.place()?;
        let sent = &value["sent"];
        self.heard = sent["seq"].clone();
        self.noted = None;
        let turn = self.page(&sent["version"]).map(|page| page.turn);
        let mut first = json!({"on": sent["on"], "target": sent["target"], "value": value});
        first["value"]
            .as_object_mut()
            .map(|value| ["sent", "op", "ran", "drew"].map(|name| value.remove(name)));
        let at = ["x", "y", "width", "height"].map(|name| &value[name]);
        let mut path = match handler {
            Value::Null => Vec::new(),
            handler => vec![json!([handler, at[0], at[1], at[2], at[3]])],
        };
        path.extend(sent["path"].as_array().into_iter().flatten().cloned());
        first["path"] = json!(path);
        first["boxes"] = sent["boxes"].clone();
        let then = sent["then"].as_array().into_iter().flatten().cloned();
        let (mut tree, mut refused, mut any) = (None, false, false);
        for mut step in std::iter::once(first).chain(then) {
            if refused && step["default"] == true || !step.is_object() {
                break;
            }
            let target = step["target"].as_u64().and_then(|target| {
                let places = &self.page(&sent["version"])?.places;
                *places.get(usize::try_from(target).ok()?)?
            });
            step["target"] = json!(target);
            let outcome = self.engine.act("step", &json!([step, turn]));
            refused = self.survive(outcome)? == Value::Bool(true);
            any |= refused;
            tree = self.settle()?.or(tree);
        }
        if any {
            self.held.push_back(self.heard.clone());
            if self.held.len() > HELD {
                self.held.pop_front();
            }
        }
        self.answer(tree, sent["reply"] == true)
    }
}
