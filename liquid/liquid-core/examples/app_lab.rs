use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Confinement, Host, ViewRequest};
use liquid_core::{
    Actor, AgentProfileId, AppCall, AppRuntime, BlockId, Created, MemoryStore, Mutation, Origin,
    PageId, Permission, PersonId, Request, Template, Workspace,
};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

const VIEW: u64 = 1;
const BINARY: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ttf", "otf", "woff", "woff2",
];

fn read(folder: &Path, root: &Path, files: &mut BTreeMap<String, String>) -> Result<(), Failure> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.strip_prefix(root)?.to_string_lossy().into_owned();
        let ending = path.extension().and_then(|end| end.to_str()).unwrap_or("");
        if name.starts_with('.') || ending == "md" {
            continue;
        }
        if path.is_dir() {
            read(&path, root, files)?;
        } else if BINARY.contains(&ending) {
            files.insert(name, STANDARD.encode(fs::read(&path)?));
        } else {
            files.insert(name, fs::read_to_string(&path)?);
        }
    }
    Ok(())
}

fn shown(error: liquid_core::Error) -> String {
    match error {
        liquid_core::Error::App(message) => message,
        other => format!("{other:?}"),
    }
}

struct Bench {
    workspace: Workspace<MemoryStore>,
    page: PageId,
}

impl Bench {
    fn holding(folder: &Path) -> Result<(Self, BlockId, BTreeMap<String, String>), Failure> {
        let mut files = BTreeMap::new();
        read(folder, folder, &mut files)?;
        let mut bench = Self::new()?;
        let block = bench.seeded("Draft", &files)?;
        Ok((bench, block, files))
    }

    fn new() -> Result<Self, Failure> {
        let mut workspace =
            Workspace::create(PersonId::new("author"), MemoryStore::default()).map_err(shown)?;
        let program = std::env::var_os("APP_WORKER").map_or_else(
            || std::env::current_exe().map(|exe| exe.with_file_name("liquid-app-worker")),
            |path| Ok(PathBuf::from(path)),
        )?;
        let confinement = Confinement::Seatbelt;
        workspace.set_app_runtime(AppRuntime {
            program,
            confinement,
        });
        let area = Mutation::CreateArea {
            id: None,
            name: "Drafts".into(),
        };
        let Some(Created::Area(area)) = Self::apply(&mut workspace, area)? else {
            return Err("no Area".into());
        };
        let page = Mutation::CreatePage {
            id: None,
            area,
            parent: None,
            title: "Draft".into(),
        };
        let Some(Created::Page(page)) = Self::apply(&mut workspace, page)? else {
            return Err("no Page".into());
        };
        Ok(Self { workspace, page })
    }

    fn apply(
        workspace: &mut Workspace<MemoryStore>,
        mutation: Mutation,
    ) -> Result<Option<Created>, Failure> {
        let actor = Actor::Person(workspace.owner().clone());
        let origin = Origin::Ui;
        let applied = workspace.apply(Request {
            actor,
            origin,
            mutation,
        });
        Ok(applied.map_err(shown)?.created)
    }

    fn seeded(&mut self, name: &str, files: &BTreeMap<String, String>) -> Result<BlockId, Failure> {
        let app = Mutation::CreateApp {
            page: self.page.clone(),
            after: None,
            name: name.into(),
            entry: "app.ts".into(),
            files: files.clone(),
        };
        let Some(Created::Block { block, .. }) = Self::apply(&mut self.workspace, app)? else {
            return Err("no App".into());
        };
        if files
            .get("app.ts")
            .is_some_and(|text| text.contains("seed:"))
        {
            let call = self.owner();
            self.workspace
                .run_action(&self.page, &block, &call, "seed", json!({}))
                .map_err(shown)?;
        }
        Ok(block)
    }

    fn owner(&self) -> AppCall {
        AppCall {
            actor: Actor::Person(self.workspace.owner().clone()),
            permission: Permission::Owner,
            origin: Origin::Ui,
        }
    }

    fn agent(&mut self) -> Result<Actor, Failure> {
        let grant = Mutation::AllowAgentGrant {
            host: "lab".into(),
            thread: "author".into(),
            profile: AgentProfileId::new("author"),
            role: Template::CanManage.id(),
            area: None,
            expires: None,
        };
        Self::apply(&mut self.workspace, grant)?;
        let profile = AgentProfileId::new("author");
        Ok(self
            .workspace
            .agent_actor("lab", "author", Some(&profile), &mut Vec::new())
            .map_err(|failure| failure.error)?)
    }

    fn check(
        &mut self,
        files: &BTreeMap<String, String>,
        block: &BlockId,
        presses: &[String],
    ) -> Result<Value, Failure> {
        let actor = self.agent()?;
        let mut run = |command: &str, mut args: Value| {
            args["app"] = json!(block.to_string());
            let answer = self.workspace.cli(actor.clone(), command, args);
            answer
                .map(|(value, _)| value)
                .map_err(|failure| failure.error)
        };
        let entry = files.get("app.ts").cloned().unwrap_or_default();
        run("app draft write", json!({"path": "app.ts", "text": entry}))?;
        let mut report = run("app check", json!({}))?;
        for press in presses {
            let (wanted, value) = press.split_once('=').unwrap_or((press, ""));
            let ui = report["ui"].as_str().unwrap_or_default().to_owned();
            let element = pressed(&ui, wanted)
                .ok_or_else(|| format!("no element with “{wanted}” can be pressed"))?;
            report = run("app press", json!({"element": element, "value": value}))?;
        }
        Ok(report)
    }
}

struct Served {
    bench: Bench,
    block: BlockId,
    call: AppCall,
    watched: BTreeMap<u64, (String, Value)>,
    acted: bool,
}

impl Served {
    fn query(&mut self, name: &str, args: Value) -> Result<Value, AppError> {
        let Bench { workspace, page } = &mut self.bench;
        workspace
            .run_query_with(page, &self.block, &self.call, name, args)
            .map(|run| run.value)
            .map_err(|error| AppError::new(AppErrorKind::Run, shown(error)))
    }

    fn answer(&mut self, answer: Result<Value, AppError>) -> Result<(), Failure> {
        let (kind, text) = match answer {
            Ok(tree) if tree["type"] == "same" => return Ok(()),
            Ok(tree) => ("tree", tree.to_string()),
            Err(error) => ("crashed", error.message().to_owned()),
        };
        say(kind, &text)
    }

    fn refresh(&mut self, worker: &mut AppWorker) -> Result<(), Failure> {
        while std::mem::take(&mut self.acted) {
            for (slot, (name, args)) in self.watched.clone() {
                let pushed = match self.query(&name, args) {
                    Ok(value) => worker.view_push(VIEW, slot, value, self),
                    Err(error) => worker.view_fail(VIEW, slot, error.message(), self),
                };
                self.answer(pushed)?;
            }
        }
        Ok(())
    }
}

impl Host for Served {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        match ViewRequest::parse(request)? {
            ViewRequest::Watch { slot, name, args } => {
                self.watched.insert(slot, (name.clone(), args.clone()));
                Ok(json!({"value": self.query(&name, args)?}))
            }
            ViewRequest::Action { name, args } => {
                let Bench { workspace, page } = &mut self.bench;
                let run = workspace.run_action(page, &self.block, &self.call, &name, args);
                self.acted = true;
                run.map(|run| run.value)
                    .map_err(|error| AppError::new(AppErrorKind::Run, shown(error)))
            }
        }
    }
}

fn say(kind: &str, text: &str) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", json!({"kind": kind, "text": text}))?;
    Ok(out.flush()?)
}

fn handler(line: &str) -> Option<String> {
    let outside: String = line.split('"').step_by(2).collect();
    let digits: String = outside
        .split('#')
        .nth(1)?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (!digits.is_empty()).then_some(digits)
}

fn pressed(ui: &str, wanted: &str) -> Option<String> {
    let lines: Vec<&str> = ui.lines().collect();
    let depth = |line: &str| line.len() - line.trim_start().len();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains(wanted))
        .find_map(|(at, line)| {
            let mut level = depth(line);
            handler(line).or_else(|| {
                lines[..at].iter().rev().find_map(|above| {
                    let outer = depth(above) < level;
                    level = level.min(depth(above));
                    outer.then(|| handler(above)).flatten()
                })
            })
        })
}

fn check(folder: &Path, presses: &[String]) -> Result<bool, Failure> {
    let (mut bench, block, files) = Bench::holding(folder)?;
    let report = bench.check(&files, &block, presses)?;
    println!("{}", report["ui"].as_str().unwrap_or_default());
    let errors = report["errors"].as_array().cloned().unwrap_or_default();
    for error in &errors {
        println!("error: {}", error.as_str().unwrap_or_default());
    }
    for note in report["notes"].as_array().into_iter().flatten() {
        println!("note: {}", note.as_str().unwrap_or_default());
    }
    if errors.is_empty() {
        println!("The draft check passed.");
    }
    Ok(errors.is_empty())
}

fn serve(folder: &Path) -> Result<bool, Failure> {
    let (mut bench, block, files) = Bench::holding(folder)?;
    say("files", &json!({"files": files}).to_string())?;
    let app = bench.workspace.app(&bench.page, &block).map_err(shown)?;
    let runtime = bench.workspace.app_runtime().map_err(shown)?;
    let mut worker = AppWorker::spawn(&runtime.program, runtime.confinement)?;
    if let Err(error) = worker.load(&app.entry, app.files.clone()) {
        say("crashed", error.message())?;
        return Ok(false);
    }
    let mut served = Served {
        call: bench.owner(),
        bench,
        block,
        watched: BTreeMap::new(),
        acted: false,
    };
    let opened = worker.open_view(VIEW, &mut served);
    served.answer(opened)?;
    served.refresh(&mut worker)?;
    for line in std::io::stdin().lock().lines() {
        let (handler, value): (u64, Value) = serde_json::from_str(&line?)?;
        if value["op"] == "fonts" {
            let files: Vec<String> = serde_json::from_value(value["files"].clone())?;
            let held: Vec<String> = serde_json::from_value(value["held"].clone())?;
            let family = runtime.font_family(&app, &files, &held)?;
            let fonts: Vec<_> = family
                .fonts
                .iter()
                .map(|font| STANDARD.encode(font))
                .collect();
            say(
                "fonts",
                &json!({"key": family.key, "fonts": fonts}).to_string(),
            )?;
            continue;
        }
        let answer = worker.view_event(VIEW, handler, value, &mut served);
        served.answer(answer)?;
        served.refresh(&mut worker)?;
    }
    Ok(true)
}

fn run() -> Result<bool, Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode, folder, presses @ ..] if mode == "check" => check(Path::new(folder), presses),
        [mode, folder] if mode == "serve" => serve(Path::new(folder)),
        _ => Err("usage: app_lab check <folder> [label[=value]]… | app_lab serve <folder>".into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
