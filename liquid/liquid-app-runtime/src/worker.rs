use crate::{
    AppError, AppErrorKind, BUILD_CACHE_BYTES, Confinement,
    bridge::Channel,
    cache::BuildCache,
    database::DATABASE_FLAG,
    database_worker,
    engine::Engine,
    error::worker,
    protocol::{Request, Response},
    transform::{self, Modules},
    tree,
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

pub(crate) fn serve(
    input: impl Read + 'static,
    output: impl Write + 'static,
) -> Result<(), AppError> {
    let channel = Rc::new(RefCell::new(Channel::new(input, output)));
    let mut session = Session {
        cache: BuildCache::new(BUILD_CACHE_BYTES),
        app: None,
        views: BTreeMap::new(),
        channel: channel.clone(),
    };
    loop {
        let received = channel.borrow_mut().receive();
        let response = match received {
            Ok(None) => return Ok(()),
            Ok(Some(payload)) => match serde_json::from_slice(&payload) {
                Ok(request) => session.handle(request),
                Err(error) => Response::Error(worker(format!("malformed request: {error}"))),
            },
            Err(error) => {
                channel.borrow_mut().send(&Response::Error(error.clone()))?;
                return Err(error);
            }
        };
        channel.borrow_mut().send(&response)?;
    }
}

pub fn worker_main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let mut args = args.into_iter();
    let flag = args.next();
    let token = args
        .next()
        .filter(|_| flag.as_deref() == Some("--confinement"));
    if token.as_deref().and_then(Confinement::from_token).is_none() {
        eprintln!(
            "liquid-app-worker runs App code only when its host confines it: pass --confinement seatbelt"
        );
        return ExitCode::from(2);
    }
    let served = match args.next().as_deref() {
        Some(DATABASE_FLAG) => {
            database_worker::serve(&mut io::stdin().lock(), &mut io::stdout().lock())
        }
        _ => serve(io::stdin().lock(), io::stdout().lock()),
    };
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("liquid-app-worker: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Session {
    cache: BuildCache,
    app: Option<(Rc<Modules>, String)>,
    views: BTreeMap<u64, Engine>,
    channel: Rc<RefCell<Channel>>,
}

impl Session {
    fn handle(&mut self, request: Request) -> Response {
        let resets_app = matches!(request, Request::Load { .. } | Request::Call { .. });
        self.channel.borrow_mut().begin_call();
        let outcome = match request {
            Request::Load { entry, files } => match self.load(entry, &files) {
                Ok(declaration) => return Response::Loaded { declaration },
                Err(error) => Err(error),
            },
            Request::Call { export, args } => {
                let outcome = self
                    .engine(None)
                    .and_then(|mut engine| engine.call(&export, &args));
                self.channel.borrow_mut().failure().map_or(outcome, Err)
            }
            Request::OpenView { view } => self.engine(Some(UI_ENTRY)).and_then(|mut engine| {
                let tree = checked(engine.view("mount", Value::Null))?;
                self.views.insert(view, engine);
                Ok(tree)
            }),
            Request::Render { view, method, args } => self.render(view, &method, args),
            Request::CloseView { view } => {
                self.views.remove(&view);
                Ok(Value::Null)
            }
            Request::Answer { .. } | Request::Refuse(_) => {
                Err(worker("the host answered outside an App call"))
            }
        };
        match outcome {
            Ok(value) => Response::Value { value },
            Err(error) => {
                if resets_app && error.kind() == AppErrorKind::Limit {
                    self.app = None;
                }
                Response::Error(error)
            }
        }
    }

    fn load(&mut self, entry: String, files: &BTreeMap<String, String>) -> Result<Value, AppError> {
        let modules = transform::link(files, |name, source| self.cache.build(name, source))?;
        let modules = Rc::new(modules);
        let declaration = Engine::new(modules.clone(), &entry, self.channel.clone())?.declaration;
        self.views.clear();
        self.app = Some((modules, entry));
        Ok(declaration)
    }

    fn engine(&self, entry: Option<&str>) -> Result<Engine, AppError> {
        let (modules, loaded) = self
            .app
            .as_ref()
            .ok_or_else(|| worker("no App is loaded"))?;
        let entry = entry.unwrap_or(loaded);
        Engine::new(modules.clone(), entry, self.channel.clone())
    }

    fn render(&mut self, view: u64, method: &str, args: Value) -> Result<Value, AppError> {
        let mut engine = self
            .views
            .remove(&view)
            .ok_or_else(|| worker("the App view is not open"))?;
        let outcome = checked(engine.view(method, args));
        if !matches!(&outcome, Err(error) if error.kind() == AppErrorKind::Limit) {
            self.views.insert(view, engine);
        }
        outcome
    }
}

fn checked(tree: Result<Value, AppError>) -> Result<Value, AppError> {
    tree.and_then(|tree| tree::check(&tree).map(|()| tree))
}
