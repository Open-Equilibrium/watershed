use crate::{
    AppError, AppErrorKind, AppSource, BUILD_CACHE_BYTES, Confinement, MAX_WORKER_RESPONSE_BYTES,
    WORKER_MEMORY_LIMIT_BYTES,
    bridge::Channel,
    cache::BuildCache,
    database::DATABASE_FLAG,
    database_worker,
    engine::{Engine, Program},
    error::{limit, worker},
    font,
    font_check::{FONT_FLAG, Verdict},
    look::Look,
    memory,
    protocol::{Request, Response, frame},
    transform,
    view::View,
};
use rustix::{
    fd::{AsRawFd, RawFd},
    fs::{Dir, Mode, OFlags, open},
};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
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
    let Some(confinement) = token.as_deref().and_then(Confinement::from_token) else {
        eprintln!(
            "liquid-app-worker runs App code only when it is confined: pass --confinement {}",
            Confinement::SYSTEM.token()
        );
        return ExitCode::from(2);
    };
    if let Err(error) = close_what_the_host_left_open() {
        eprintln!("liquid-app-worker: its open files are unknown: {error}");
        return ExitCode::FAILURE;
    }
    let work = args.next();
    if let Err(error) = confine(confinement) {
        let _ = io::stdout().write_all(&unprotected(work.as_deref(), &error));
        return ExitCode::FAILURE;
    }
    let served = match work.as_deref() {
        Some(FONT_FLAG) => font::serve(&mut io::stdin().lock(), &mut io::stdout().lock()),
        Some(DATABASE_FLAG) => {
            database_worker::serve(&mut io::stdin().lock(), &mut io::stdout().lock())
        }
        _ => {
            memory::cap(WORKER_MEMORY_LIMIT_BYTES, Some(last_words()));
            serve(io::stdin().lock(), io::stdout().lock())
        }
    };
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("liquid-app-worker: {error}");
            ExitCode::FAILURE
        }
    }
}

fn confine(confinement: Confinement) -> io::Result<()> {
    match confinement {
        #[cfg(any(test, feature = "unconfined-for-tests"))]
        Confinement::UnconfinedForTests => Ok(()),
        Confinement::Seatbelt if cfg!(target_os = "macos") => Ok(()),
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        Confinement::Seccomp => crate::seccomp::confine(),
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

fn unprotected(work: Option<&str>, error: &io::Error) -> Vec<u8> {
    let reason = format!(
        "Apps cannot run on this computer: its system does not offer the protection they need ({error})"
    );
    match work {
        Some(DATABASE_FLAG) => frame(
            &Err::<(), _>(crate::database::Refusal::Unprotected(reason)),
            crate::MAX_DATABASE_ANSWER_BYTES,
        ),
        Some(FONT_FLAG) => font::answer(&Verdict::Refused { reason }, &[]),
        _ => frame(&Response::Ended(worker(reason)), MAX_WORKER_RESPONSE_BYTES),
    }
    .unwrap_or_default()
}

fn close_what_the_host_left_open() -> rustix::io::Result<()> {
    let (_list, files) = left_open()?;
    for file in files {
        unsafe { rustix::io::close(file) };
    }
    Ok(())
}

fn left_open() -> rustix::io::Result<(Dir, BTreeSet<RawFd>)> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut list = Dir::new(open("/dev/fd", flags, Mode::empty())?)?;
    let mut files = BTreeSet::new();
    while let Some(file) = list.read() {
        files.extend(file?.file_name().to_string_lossy().parse::<RawFd>());
    }
    let own = list.fd()?.as_raw_fd();
    files.retain(|file| *file > 2 && *file != own);
    Ok((list, files))
}

fn last_words() -> Vec<u8> {
    let error = limit(format!(
        "the App takes more than {} MB of memory to build or draw; use fewer elements, shorter styles or smaller files",
        WORKER_MEMORY_LIMIT_BYTES / 1024 / 1024
    ));
    frame(&Response::Ended(error), MAX_WORKER_RESPONSE_BYTES).unwrap_or_default()
}

struct App {
    program: Program,
    entry: String,
    look: Rc<Look>,
}

struct Session {
    cache: BuildCache,
    app: Option<App>,
    views: BTreeMap<u64, Result<View, AppError>>,
    channel: Rc<RefCell<Channel>>,
}

impl Session {
    fn handle(&mut self, request: Request) -> Response {
        let resets_app = matches!(request, Request::Load { .. } | Request::Call { .. });
        self.channel.borrow_mut().begin_call();
        let outcome = match request {
            Request::Load { entry, app } => match self.load(entry, &app) {
                Ok((declaration, notes)) => return Response::Loaded { declaration, notes },
                Err(error) => Err(error),
            },
            Request::Call { export, args } => {
                let outcome = self
                    .engine(None)
                    .and_then(|mut engine| engine.call(&export, &args));
                self.channel.borrow_mut().failure().map_or(outcome, Err)
            }
            Request::OpenView { view, failed } => self.open(view, failed),
            Request::Render { view, method, args } => self.render(view, &method, args),
            Request::Review { view, files } => self.held(view).and_then(|held| held.review(&files)),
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

    fn load(&mut self, entry: String, app: &AppSource) -> Result<(Value, Vec<String>), AppError> {
        let modules = transform::link(app, |name, source| self.cache.build(name, source))?;
        let look = Rc::new(Look::new(app, &modules, UI_ENTRY)?);
        let program = Program::new(modules);
        let declaration = Engine::new(&program, &entry, self.channel.clone())?.declaration;
        let notes = look.notes().to_vec();
        self.views.clear();
        self.app = Some(App {
            program,
            entry,
            look,
        });
        Ok((declaration, notes))
    }

    fn engine(&self, entry: Option<&str>) -> Result<Engine, AppError> {
        let app = self
            .app
            .as_ref()
            .ok_or_else(|| worker("no App is loaded"))?;
        let entry = entry.unwrap_or(&app.entry);
        Engine::new(&app.program, entry, self.channel.clone())
    }

    fn open(&mut self, view: u64, failed: Option<String>) -> Result<Value, AppError> {
        let look = self.app.as_ref().map(|app| app.look.clone());
        let opened = self
            .engine(Some(UI_ENTRY))
            .and_then(|engine| View::open(engine, look.unwrap_or_default(), failed));
        let (held, outcome) = match opened {
            Ok((opened, tree)) => (Ok(opened), Ok(tree)),
            Err(error) => (Err(error.clone()), Err(error)),
        };
        self.views.insert(view, held);
        outcome
    }

    fn held(&mut self, view: u64) -> Result<&mut View, AppError> {
        let held = self.views.get_mut(&view);
        let held = held.ok_or_else(|| worker("the App view is not open"))?;
        held.as_mut().map_err(|first| first.clone())
    }

    fn render(&mut self, view: u64, method: &str, args: Value) -> Result<Value, AppError> {
        let held = self.views.get_mut(&view);
        let held = held.ok_or_else(|| worker("the App view is not open"))?;
        let open = held.as_mut().map_err(|first| first.clone())?;
        let outcome = open.render(method, args);
        if let Err(error) = &outcome
            && error.kind() == AppErrorKind::Limit
        {
            *held = Err(error.clone());
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_host_left_open_leaves_out_the_list_itself() {
        let inherited = open("/etc/hosts", OFlags::RDONLY, Mode::empty()).unwrap();
        let (list, files) = left_open().unwrap();
        assert!(files.contains(&inherited.as_raw_fd()), "{files:?}");
        assert!(!files.contains(&list.fd().unwrap().as_raw_fd()));
        assert!(files.iter().all(|file| *file > 2), "{files:?}");
    }
}
