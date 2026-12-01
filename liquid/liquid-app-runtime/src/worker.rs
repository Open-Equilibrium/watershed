use crate::{
    AppError, AppErrorKind, BUILD_CACHE_BYTES, Confinement, MAX_REQUEST_BYTES,
    cache::{self, BuildCache},
    engine::{Engine, Modules},
    protocol::{self, Request, Response},
    sdk::SDK_MODULE,
    transform,
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    process::ExitCode,
    rc::Rc,
};

pub fn serve(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let mut session = Session {
        cache: BuildCache::new(BUILD_CACHE_BYTES),
        app: None,
    };
    loop {
        let payload = match protocol::read_frame(&mut input, MAX_REQUEST_BYTES) {
            Ok(Some(payload)) => payload,
            Ok(None) => return Ok(()),
            Err(error) => {
                if error.kind() == io::ErrorKind::InvalidData {
                    protocol::send(
                        &mut output,
                        &Response::error(AppError::new(
                            AppErrorKind::Limit,
                            format!(
                                "request exceeds the message limit of {MAX_REQUEST_BYTES} bytes"
                            ),
                        )),
                    )?;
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
        protocol::send(&mut output, &response)?;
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
    app: Option<Engine>,
}

impl Session {
    fn handle(&mut self, request: Request) -> Response {
        let outcome = match request {
            Request::Load { entry, files } => self
                .load(&entry, &files)
                .map(|rebuilt| Response::Loaded { rebuilt }),
            Request::Call { export, args } => self
                .call(&export, &args)
                .map(|value| Response::Value { value }),
        };
        outcome.unwrap_or_else(|error| {
            if error.kind() == AppErrorKind::Limit {
                self.app = None;
            }
            Response::error(error)
        })
    }

    fn load(&mut self, entry: &str, files: &BTreeMap<String, String>) -> Result<usize, AppError> {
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
        self.app = Some(Engine::new(Rc::new(modules), entry, &code)?);
        Ok(rebuilt)
    }

    fn call(&mut self, export: &str, args: &[Value]) -> Result<Value, AppError> {
        let app = self
            .app
            .as_mut()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "no App is loaded"))?;
        app.call(export, args)
    }
}
