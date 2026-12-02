use crate::{
    AppError, AppErrorKind,
    bridge::{self, Channel},
    limits::{CPU_TIME_LIMIT_MS, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES},
    sdk::{SDK_MODULE, SDK_SOURCE},
    transform::{self, Built},
};
use rquickjs::{
    Context, Ctx, Error as JsError, FromJs, Function, Module, Object, Persistent, Runtime, Value,
    convert::Coerced,
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
    prelude::Rest,
};
use rustix::time::{ClockId, clock_gettime};
use serde_json::Value as Json;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

const HOST_GLOBAL: &str = "__liquid_host";

pub type Modules = BTreeMap<String, Rc<Built>>;

const NANOS_PER_MILLI: u64 = 1_000_000;

fn thread_cpu_nanos() -> u64 {
    let time = clock_gettime(ClockId::ThreadCPUTime);
    (time.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(time.tv_nsec as u64)
}

fn cpu_deadline() -> u64 {
    thread_cpu_nanos().saturating_add(CPU_TIME_LIMIT_MS * NANOS_PER_MILLI)
}

pub struct Engine {
    namespace: Persistent<Object<'static>>,
    context: Context,
    modules: Rc<Modules>,
    deadline: Rc<Cell<u64>>,
    cpu_limit_hit: Rc<Cell<bool>>,
    declaration: Json,
}

struct AppResolver {
    modules: Rc<Modules>,
}

impl Resolver for AppResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        transform::resolve(|file| self.modules.contains_key(file), base, name)
            .ok_or_else(|| JsError::new_resolving(base, name))
    }
}

struct AppLoader {
    modules: Rc<Modules>,
}

impl Loader for AppLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let code = if name == SDK_MODULE {
            SDK_SOURCE
        } else {
            match self.modules.get(name) {
                Some(built) => built.code.as_str(),
                None => return Err(JsError::new_loading(name)),
            }
        };
        Module::declare(ctx.clone(), name, code)
    }
}

impl Engine {
    pub fn new(
        modules: Rc<Modules>,
        entry: &str,
        code: &str,
        channel: Rc<RefCell<Channel>>,
    ) -> Result<Self, AppError> {
        let runtime = Runtime::new().map_err(|error| worker_error("the QuickJS runtime", error))?;
        runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
        runtime.set_max_stack_size(STACK_LIMIT_BYTES);
        let deadline = Rc::new(Cell::new(0));
        let cpu_limit_hit = Rc::new(Cell::new(false));
        let (expiring, hit) = (deadline.clone(), cpu_limit_hit.clone());
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let expired = thread_cpu_nanos() > expiring.get();
            if expired {
                hit.set(true);
            }
            expired
        })));
        runtime.set_loader(
            AppResolver {
                modules: modules.clone(),
            },
            AppLoader {
                modules: modules.clone(),
            },
        );
        let context = Context::full(&runtime)
            .map_err(|error| worker_error("the JavaScript context", error))?;
        deadline.set(cpu_deadline());
        cpu_limit_hit.set(false);
        let (namespace, declaration) = context.with(
            |ctx| -> Result<(Persistent<Object<'static>>, Json), AppError> {
                let host = Function::new(ctx.clone(), move |request: String| {
                    bridge::reply(&channel, request)
                })
                .map_err(|error| worker_error("the host bridge", error))?;
                ctx.globals()
                    .set(HOST_GLOBAL, host)
                    .map_err(|error| worker_error("the host bridge", error))?;
                let module = Module::declare(ctx.clone(), entry, code)
                    .map_err(|error| classify(&ctx, error, &modules, &cpu_limit_hit))?;
                let (module, promise) = module
                    .eval()
                    .map_err(|error| classify(&ctx, error, &modules, &cpu_limit_hit))?;
                promise
                    .finish::<()>()
                    .map_err(|error| classify(&ctx, error, &modules, &cpu_limit_hit))?;
                let namespace = module
                    .namespace()
                    .map_err(|error| classify(&ctx, error, &modules, &cpu_limit_hit))?;
                ctx.globals()
                    .remove(HOST_GLOBAL)
                    .map_err(|error| worker_error("the host bridge", error))?;
                let declaration = declaration_of(&ctx, &namespace)?;
                Ok((Persistent::save(&ctx, namespace), declaration))
            },
        )?;
        Ok(Self {
            namespace,
            context,
            modules,
            deadline,
            cpu_limit_hit,
            declaration,
        })
    }

    pub fn declaration(&self) -> &Json {
        &self.declaration
    }

    pub fn start_cpu_window(&mut self) {
        self.deadline.set(cpu_deadline());
        self.cpu_limit_hit.set(false);
    }

    pub fn call(&mut self, export: &str, args: &[Json]) -> Result<Json, AppError> {
        let modules = self.modules.clone();
        let cpu_limit_hit = self.cpu_limit_hit.clone();
        let namespace = self.namespace.clone();
        self.context.with(|ctx| -> Result<Json, AppError> {
            let fail = |error| classify(&ctx, error, &modules, &cpu_limit_hit);
            let namespace = namespace.clone().restore(&ctx).map_err(fail)?;
            let value = export_of(&ctx, &namespace, export).map_err(fail)?;
            if !value.is_function() {
                return Err(AppError::new(
                    AppErrorKind::Run,
                    format!("the App has no function export named {export}"),
                ));
            }
            let function = Function::from_js(&ctx, value).map_err(fail)?;
            let values = args
                .iter()
                .map(|arg| ctx.json_parse(arg.to_string()))
                .collect::<rquickjs::Result<Vec<Value>>>()
                .map_err(fail)?;
            let result: Value = function.call((Rest(values),)).map_err(fail)?;
            if result.is_promise() {
                return Err(AppError::new(
                    AppErrorKind::Run,
                    format!("{export} returned a Promise; App exports return JSON values"),
                ));
            }
            match ctx.json_stringify(result).map_err(fail)? {
                Some(text) => {
                    let text = text.to_string().map_err(fail)?;
                    serde_json::from_str(&text).map_err(|error| worker_error("the result", error))
                }
                None => Ok(Json::Null),
            }
        })
    }
}

pub enum ViewCall {
    Mount,
    Dispatch { handler: u64, value: Json },
    Push { slot: u64, value: Json },
    Fail { slot: u64, message: String },
}

impl Engine {
    pub fn view(&mut self, call: ViewCall) -> Result<Json, AppError> {
        let modules = self.modules.clone();
        let cpu_limit_hit = self.cpu_limit_hit.clone();
        let namespace = self.namespace.clone();
        self.context.with(|ctx| -> Result<Json, AppError> {
            let fail = |error| classify(&ctx, error, &modules, &cpu_limit_hit);
            let parse = |text: String| ctx.json_parse(text).map_err(fail);
            let api: Object = ctx.globals().get("__liquid_view").map_err(fail)?;
            let (method, args): (&str, Vec<Value>) = match call {
                ViewCall::Mount => {
                    let namespace = namespace.clone().restore(&ctx).map_err(fail)?;
                    let component = default_member(&ctx, &namespace, "").map_err(fail)?;
                    ("mount", vec![component])
                }
                ViewCall::Dispatch { handler, value } => (
                    "dispatch",
                    vec![parse(handler.to_string())?, parse(value.to_string())?],
                ),
                ViewCall::Push { slot, value } => (
                    "push",
                    vec![parse(slot.to_string())?, parse(value.to_string())?],
                ),
                ViewCall::Fail { slot, message } => (
                    "fail",
                    vec![
                        parse(slot.to_string())?,
                        parse(Json::from(message).to_string())?,
                    ],
                ),
            };
            let function: Function = api.get(method).map_err(fail)?;
            let rendered: Value = function.call((Rest(args),)).map_err(fail)?;
            let rendered = match rendered.as_promise() {
                Some(promise) => promise.finish::<Value>().map_err(fail)?,
                None => rendered,
            };
            match ctx.json_stringify(rendered).map_err(fail)? {
                Some(text) => {
                    let text = text.to_string().map_err(fail)?;
                    serde_json::from_str(&text).map_err(|error| worker_error("the view", error))
                }
                None => Ok(Json::Null),
            }
        })
    }
}

fn export_of<'js>(
    ctx: &Ctx<'js>,
    namespace: &Object<'js>,
    path: &str,
) -> rquickjs::Result<Value<'js>> {
    if !path.contains('.') {
        return namespace.get(path);
    }
    let mut value = default_member(ctx, namespace, "")?;
    for part in path.split('.') {
        match value.as_object().cloned() {
            Some(object) => value = object.get(part)?,
            None => return Ok(Value::new_undefined(ctx.clone())),
        }
    }
    Ok(value)
}

fn default_member<'js>(
    ctx: &Ctx<'js>,
    namespace: &Object<'js>,
    member: &str,
) -> rquickjs::Result<Value<'js>> {
    match namespace.get::<_, Value>("default")?.as_object().cloned() {
        Some(object) if !member.is_empty() => object.get(member),
        Some(object) => Ok(object.into_value()),
        None => Ok(Value::new_undefined(ctx.clone())),
    }
}

fn declaration_of<'js>(ctx: &Ctx<'js>, namespace: &Object<'js>) -> Result<Json, AppError> {
    let value = default_member(ctx, namespace, "declaration")
        .map_err(|error| worker_error("the App declaration", error))?;
    if value.is_undefined() {
        return Ok(Json::Null);
    }
    match ctx
        .json_stringify(value)
        .map_err(|error| worker_error("the App declaration", error))?
    {
        Some(text) => {
            let text = text
                .to_string()
                .map_err(|error| worker_error("the App declaration", error))?;
            serde_json::from_str(&text).map_err(|error| worker_error("the App declaration", error))
        }
        None => Ok(Json::Null),
    }
}

fn worker_error(what: &str, error: impl std::fmt::Display) -> AppError {
    AppError::new(
        AppErrorKind::Worker,
        format!("{what} is unavailable: {error}"),
    )
}

fn limit(message: String) -> AppError {
    AppError::new(AppErrorKind::Limit, message)
}

fn classify(
    ctx: &Ctx<'_>,
    error: JsError,
    modules: &Modules,
    cpu_limit_hit: &Cell<bool>,
) -> AppError {
    if cpu_limit_hit.get() {
        return limit(format!(
            "App exceeded its CPU time limit of {CPU_TIME_LIMIT_MS} ms"
        ));
    }
    match error {
        JsError::Allocation => limit(format!(
            "App exceeded its memory limit of {MEMORY_LIMIT_BYTES} bytes"
        )),
        JsError::Exception => {
            let exception = ctx.catch();
            let (name, message, stack) = describe(ctx, &exception);
            if message.contains("out of memory") {
                limit(format!(
                    "App exceeded its memory limit of {MEMORY_LIMIT_BYTES} bytes"
                ))
            } else if message.contains("Maximum call stack size exceeded") {
                limit(format!(
                    "App exceeded its stack limit of {STACK_LIMIT_BYTES} bytes"
                ))
            } else {
                let text = if name.is_empty() {
                    message
                } else {
                    format!("{name}: {message}")
                };
                let location = locate(&stack, modules).unwrap_or_default();
                AppError::new(AppErrorKind::Run, format!("{location}{text}"))
            }
        }
        other => AppError::new(AppErrorKind::Run, other.to_string()),
    }
}

fn describe<'js>(ctx: &Ctx<'js>, exception: &Value<'js>) -> (String, String, String) {
    match exception.as_object() {
        Some(object) => {
            let field = |key: &str| {
                object
                    .get::<_, Option<Coerced<String>>>(key)
                    .ok()
                    .flatten()
                    .map(|value| value.0)
                    .unwrap_or_default()
            };
            (field("name"), field("message"), field("stack"))
        }
        None => {
            let text = Coerced::<String>::from_js(ctx, exception.clone())
                .map(|value| value.0)
                .unwrap_or_default();
            (String::new(), text, String::new())
        }
    }
}

fn locate(stack: &str, modules: &Modules) -> Option<String> {
    for line in stack.lines() {
        for (name, built) in modules {
            let Some(rest) = frame_rest(line, name) else {
                continue;
            };
            if let Some(located) = locate_in(built, name, rest) {
                return Some(located);
            }
        }
    }
    None
}

fn frame_rest<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}:");
    line.match_indices(&needle)
        .find(|(at, _)| {
            line[..*at].chars().next_back().is_none_or(|before| {
                !(before.is_alphanumeric() || matches!(before, '_' | '.' | '/' | '-'))
            })
        })
        .map(|(at, _)| &line[at + needle.len()..])
}

fn locate_in(built: &Built, name: &str, rest: &str) -> Option<String> {
    let (generated_line, rest) = take_number(rest)?;
    let (generated_column, _) = take_number(rest.strip_prefix(':')?)?;
    let map = oxc_sourcemap::SourceMap::from_json_string(&built.map).ok()?;
    let table = map.generate_lookup_table();
    let token = map.lookup_token(
        &table,
        generated_line.checked_sub(1)?,
        generated_column.checked_sub(1)?,
    )?;
    Some(format!(
        "{name}:{}:{}: ",
        token.get_src_line() + 1,
        token.get_src_col() + 1
    ))
}

fn take_number(text: &str) -> Option<(u32, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let number = text[..digits].parse().ok()?;
    Some((number, &text[digits..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_on_a_new_engine_shares_the_cpu_budget_its_evaluation_started() {
        let source = "export function spin() {\n  let n = 0;\n  for (let i = 0; i < 1000000; i++) n += i;\n  return n;\n}\n";
        let built = Built {
            code: source.into(),
            ..Built::default()
        };
        let modules: Rc<Modules> = Rc::new(BTreeMap::from([("app.ts".to_owned(), Rc::new(built))]));
        let channel = Rc::new(RefCell::new(Channel::new(
            std::io::empty(),
            std::io::sink(),
        )));
        let mut engine = Engine::new(modules, "app.ts", source, channel).unwrap();
        engine
            .deadline
            .set(thread_cpu_nanos().saturating_sub(NANOS_PER_MILLI));
        let Err(error) = engine.call("spin", &[]) else {
            panic!("the evaluation spent the budget, so the call is refused")
        };
        assert_eq!(error.kind(), AppErrorKind::Limit);
    }
}
