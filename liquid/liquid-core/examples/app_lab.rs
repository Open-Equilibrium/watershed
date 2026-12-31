use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Mutex, PoisonError};

use liquid_app_runtime::{Confinement, is_asset};
use liquid_core::{
    Actor, AgentProfileId, AppAsset, AppCall, AppRuntime, BlockId, Created, MemoryStore, Mutation,
    Origin, PageId, Permission, PersonId, Request, Template, Workspace,
};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

const EMPTY: &str = r#"import { app } from "liquid:app";
export default app({ tables: {}, queries: {}, actions: {} });"#;

#[derive(Default)]
struct Files {
    texts: BTreeMap<String, String>,
    assets: BTreeMap<String, Vec<u8>>,
}

fn read(folder: &Path, root: &Path, files: &mut Files) -> Result<(), Failure> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.strip_prefix(root)?.to_string_lossy().into_owned();
        let ending = path.extension().and_then(|end| end.to_str()).unwrap_or("");
        if name.starts_with('.') || ending == "md" {
            continue;
        }
        if path.is_dir() {
            read(&path, root, files)?;
        } else if is_asset(&name) {
            files.assets.insert(name, fs::read(&path)?);
        } else {
            files.texts.insert(name, fs::read_to_string(&path)?);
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
    fn holding(folder: &Path) -> Result<(Self, BlockId, Files), Failure> {
        let mut files = Files::default();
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
        let confinement = Confinement::SYSTEM;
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
            table: None,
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

    fn seeded(&mut self, name: &str, files: &Files) -> Result<BlockId, Failure> {
        let page = self.page.clone();
        let app = Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: name.into(),
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".into(), EMPTY.into())]),
        };
        let Some(Created::Block { block, .. }) = Self::apply(&mut self.workspace, app)? else {
            return Err("no App".into());
        };
        let runtime = self.workspace.app_runtime().map_err(shown)?;
        for (path, bytes) in &files.assets {
            let facts = runtime.inspect(path, bytes).map_err(shown)?;
            let asset = self.workspace.keep_asset(facts, bytes).map_err(shown)?;
            let asset = Mutation::SetAppDraftAsset {
                page: page.clone(),
                block: block.clone(),
                path: path.clone(),
                asset,
            };
            Self::apply(&mut self.workspace, asset)?;
        }
        for (path, text) in &files.texts {
            let text = Mutation::SetAppDraftFile {
                page: page.clone(),
                block: block.clone(),
                path: path.clone(),
                text: text.clone(),
            };
            Self::apply(&mut self.workspace, text)?;
        }
        let checked = Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        };
        Self::apply(&mut self.workspace, checked)?;
        let summary = self.workspace.app_summary(&page, &block).map_err(shown)?;
        let applied = Mutation::ApplyAppDraft {
            page,
            block: block.clone(),
            draft: summary.draft.ok_or("no draft")?.content,
            number: 2,
            confirm: false,
        };
        Self::apply(&mut self.workspace, applied)?;
        if files
            .texts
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
        files: &Files,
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
        let entry = files.texts.get("app.ts").cloned().unwrap_or_default();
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

fn say(kind: &str, text: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", json!({"kind": kind, "text": text}))?;
    out.flush()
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
    let (mut bench, block, _) = Bench::holding(folder)?;
    let owner = Actor::Person(bench.workspace.owner().clone());
    let render = bench.workspace.app_render(&owner, &block.to_string());
    let render = render.map_err(|failure| failure.error)?;
    let workspace = Mutex::new(bench.workspace);
    let read = move |asset: &AppAsset| {
        let mut workspace = workspace.lock().unwrap_or_else(PoisonError::into_inner);
        workspace.asset_bytes(asset)
    };
    let open = match render.open(Box::new(read)) {
        Ok(open) => open,
        Err(failure) => {
            say("crashed", &failure.error)?;
            return Ok(false);
        }
    };
    let lines = std::io::stdin().lock().lines();
    open.serve(lines, say).map_err(|failure| failure.error)?;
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
