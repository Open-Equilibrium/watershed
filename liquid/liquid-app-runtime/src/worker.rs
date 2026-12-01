use crate::{
    AppError, AppErrorKind, BUILD_CACHE_BYTES, Confinement, MAX_REQUEST_BYTES, MAX_VIEW_BYTES,
    MAX_VIEW_NODES,
    bridge::Channel,
    cache::{self, BuildCache},
    engine::{Engine, Modules, ViewCall},
    protocol::{Request, Response},
    sdk::SDK_MODULE,
    transform,
};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::{self, Read, Write},
    process::ExitCode,
    rc::Rc,
};

const UI_ENTRY: &str = "ui.tsx";

pub fn serve(input: impl Read + 'static, output: impl Write + 'static) -> io::Result<()> {
    let channel = Rc::new(RefCell::new(Channel::new(input, output)));
    let mut session = Session {
        cache: BuildCache::new(BUILD_CACHE_BYTES),
        app: None,
        views: BTreeMap::new(),
        channel: channel.clone(),
    };
    loop {
        let read = channel.borrow_mut().read_request();
        let payload = match read {
            Ok(Some(payload)) => payload,
            Ok(None) => return Ok(()),
            Err(error) => {
                if error.kind() == io::ErrorKind::InvalidData {
                    channel.borrow_mut().send(&Response::error(AppError::new(
                        AppErrorKind::Limit,
                        format!("request exceeds the message limit of {MAX_REQUEST_BYTES} bytes"),
                    )))?;
                }
                return Err(error);
            }
        };
        let response = match serde_json::from_slice::<Request>(&payload) {
            Ok(request) => session.handle(request),
            Err(error) => Response::error(AppError::new(
                AppErrorKind::Worker,
                format!("malformed request: {error}"),
            )),
        };
        channel.borrow_mut().send(&response)?;
    }
}

pub fn worker_main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let mut args = args.into_iter();
    let confined = args.next().as_deref() == Some("--confinement")
        && args
            .next()
            .as_deref()
            .and_then(Confinement::from_token)
            .is_some();
    if !confined {
        eprintln!(
            "liquid-app-worker runs App code only when its host confines it: pass --confinement seatbelt"
        );
        return ExitCode::from(2);
    }
    match serve(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("liquid-app-worker: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Session {
    cache: BuildCache,
    app: Option<Loaded>,
    views: BTreeMap<u64, Engine>,
    channel: Rc<RefCell<Channel>>,
}

struct Loaded {
    modules: Rc<Modules>,
    entry: String,
    code: String,
}

impl Session {
    fn handle(&mut self, request: Request) -> Response {
        let outcome = match request {
            Request::Load { entry, files } => {
                self.load(&entry, &files)
                    .map(|(rebuilt, declaration)| Response::Loaded {
                        rebuilt,
                        declaration,
                    })
            }
            Request::Call { export, args } => self
                .call(&export, &args)
                .map(|value| Response::Value { value }),
            Request::OpenView { view } => {
                self.open_view(view).map(|tree| Response::Rendered { tree })
            }
            Request::ViewEvent {
                view,
                handler,
                value,
            } => self.render(view, ViewCall::Dispatch { handler, value }),
            Request::ViewPush { view, slot, value } => {
                self.render(view, ViewCall::Push { slot, value })
            }
            Request::ViewFail {
                view,
                slot,
                message,
            } => self.render(view, ViewCall::Fail { slot, message }),
            Request::CloseView { view } => {
                self.views.remove(&view);
                Ok(Response::Value { value: Value::Null })
            }
            Request::Answer { .. } | Request::Refuse { .. } => Err(AppError::new(
                AppErrorKind::Worker,
                "the host answered outside an App call",
            )),
        };
        outcome.unwrap_or_else(|error| {
            if error.kind() == AppErrorKind::Limit {
                self.app = None;
            }
            Response::error(error)
        })
    }

    fn load(
        &mut self,
        entry: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<(usize, Value), AppError> {
        let mut modules = Modules::new();
        let mut rebuilt = 0;
        for (name, source) in files {
            if !transform::is_app_file(name) {
                return Err(AppError::new(
                    AppErrorKind::Build,
                    format!("{name}: Apps hold .ts, .tsx and .js files at relative paths"),
                ));
            }
            let key = cache::key(name, source);
            let built = match self.cache.get(&key) {
                Some(hit) => hit,
                None => {
                    rebuilt += 1;
                    self.cache.insert(key, transform::build(name, source)?)
                }
            };
            modules.insert(name.clone(), built);
        }
        for (name, built) in &modules {
            for import in &built.imports {
                if transform::resolve(|file| modules.contains_key(file), name, &import.specifier)
                    .is_none()
                {
                    let reason = if import.specifier.starts_with("./")
                        || import.specifier.starts_with("../")
                    {
                        format!("no App file matches '{}'", import.specifier)
                    } else {
                        format!(
                            "'{}' is not an App file or '{SDK_MODULE}'; Apps import only their own files",
                            import.specifier
                        )
                    };
                    return Err(AppError::new(
                        AppErrorKind::Build,
                        format!("{name}:{}:{}: {reason}", import.line, import.column),
                    ));
                }
            }
        }
        let code = modules
            .get(entry)
            .map(|built| built.code.clone())
            .ok_or_else(|| {
                AppError::new(
                    AppErrorKind::Build,
                    format!("the App has no entry file {entry}"),
                )
            })?;
        let modules = Rc::new(modules);
        let engine = Engine::new(modules.clone(), entry, &code, self.channel.clone())?;
        let declaration = engine.declaration().clone();
        self.views.clear();
        self.app = Some(Loaded {
            modules,
            entry: entry.to_owned(),
            code,
        });
        Ok((rebuilt, declaration))
    }

    fn open_view(&mut self, view: u64) -> Result<Value, AppError> {
        let loaded = self
            .app
            .as_ref()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "no App is loaded"))?;
        let code = loaded
            .modules
            .get(UI_ENTRY)
            .map(|built| built.code.clone())
            .ok_or_else(|| {
                AppError::new(AppErrorKind::Build, format!("the App has no {UI_ENTRY}"))
            })?;
        let modules = loaded.modules.clone();
        self.channel.borrow_mut().begin_call();
        let mut engine = Engine::new(modules, UI_ENTRY, &code, self.channel.clone())?;
        let tree = self.finish_view(engine.view(ViewCall::Mount))?;
        self.views.insert(view, engine);
        Ok(tree)
    }

    fn render(&mut self, view: u64, call: ViewCall) -> Result<Response, AppError> {
        let mut engine = self
            .views
            .remove(&view)
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "the App view is not open"))?;
        self.channel.borrow_mut().begin_call();
        let outcome = self.finish_view(engine.view(call));
        if !matches!(&outcome, Err(error) if error.kind() == AppErrorKind::Limit) {
            self.views.insert(view, engine);
        }
        outcome.map(|tree| Response::Rendered { tree })
    }

    fn finish_view(&mut self, outcome: Result<Value, AppError>) -> Result<Value, AppError> {
        self.channel.borrow_mut().take_refusal();
        let tree = outcome?;
        if count_nodes(&tree) > MAX_VIEW_NODES {
            return Err(AppError::new(
                AppErrorKind::Limit,
                format!("the App view has more than {MAX_VIEW_NODES} nodes"),
            ));
        }
        if tree.to_string().len() > MAX_VIEW_BYTES {
            return Err(AppError::new(
                AppErrorKind::Limit,
                format!("the App view is over {MAX_VIEW_BYTES} bytes"),
            ));
        }
        Ok(tree)
    }

    fn call(&mut self, export: &str, args: &[Value]) -> Result<Value, AppError> {
        let app = self
            .app
            .as_ref()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "no App is loaded"))?;
        self.channel.borrow_mut().begin_call();
        let outcome = Engine::new(
            app.modules.clone(),
            &app.entry,
            &app.code,
            self.channel.clone(),
        )
        .and_then(|mut engine| engine.call(export, args));
        match self.channel.borrow_mut().take_refusal() {
            Some(refusal) => Err(refusal),
            None => outcome,
        }
    }
}

fn count_nodes(tree: &Value) -> usize {
    1 + tree["children"].as_array().map_or(0, |children| {
        children
            .iter()
            .filter(|child| child.is_object())
            .map(count_nodes)
            .sum()
    })
}
