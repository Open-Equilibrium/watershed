use crate::{
    AppError, CPU_TIME_LIMIT_MS, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES,
    bridge::Channel,
    css,
    error::{build, limit, run, worker},
    transform::{Modules, SDK_MODULE, SDK_SOURCE, resolve},
};
use rquickjs::{
    Context, Ctx, Error as JsError, FromJs, Function, IntoJs, Module, Object, Persistent, Runtime,
    Value,
    convert::Coerced,
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
    prelude::Rest,
};
use rustix::time::{ClockId, clock_gettime};
use serde_json::Value as Json;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const HOST_GLOBAL: &str = "__liquid_host";
const CSS_GLOBAL: &str = "__liquid_css";

#[derive(Clone)]
struct AppModules(Rc<Modules>);

impl Resolver for AppModules {
    fn resolve(
        &mut self,
        _: &Ctx<'_>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'_>>,
    ) -> rquickjs::Result<String> {
        resolve(|file| self.0.contains_key(file), base, name)
            .ok_or_else(|| JsError::new_resolving(base, name))
    }
}

impl Loader for AppModules {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let code = match self.0.get(name) {
            Some(built) => built.code.as_str(),
            None if name == SDK_MODULE => SDK_SOURCE,
            None => return Err(JsError::new_loading(name)),
        };
        Module::declare(ctx.clone(), name, code)
    }
}

pub struct Engine {
    namespace: Persistent<Object<'static>>,
    context: Context,
    modules: Rc<Modules>,
    deadline: Rc<Cell<u64>>,
    pub declaration: Json,
}

impl Engine {
    pub fn new(
        modules: Rc<Modules>,
        entry: &str,
        channel: Rc<RefCell<Channel>>,
    ) -> Result<Self, AppError> {
        let code = modules
            .get(entry)
            .ok_or_else(|| build(format!("the App has no entry file {entry}")))?;
        let runtime = Runtime::new().map_err(unavailable)?;
        runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
        runtime.set_max_stack_size(STACK_LIMIT_BYTES);
        let deadline = Rc::new(Cell::new(cpu_deadline()));
        let expiring = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || thread_cpu_nanos() > expiring.get())));
        runtime.set_loader(AppModules(modules.clone()), AppModules(modules.clone()));
        let context = Context::full(&runtime).map_err(unavailable)?;
        let (namespace, declaration) = context.with(|ctx| {
            let evaluated = (|| -> rquickjs::Result<_> {
                let host = Function::new(ctx.clone(), move |request: String| {
                    channel.borrow_mut().reply(&request)
                })?;
                ctx.globals().set(HOST_GLOBAL, host)?;
                let check = Function::new(ctx.clone(), |name: String, value: String| {
                    css::inline(&name, &value).err()
                })?;
                ctx.globals().set(CSS_GLOBAL, check)?;
                let (module, promise) =
                    Module::declare(ctx.clone(), entry, code.code.as_str())?.eval()?;
                promise.finish::<()>()?;
                let namespace = module.namespace()?;
                ctx.globals().remove(HOST_GLOBAL)?;
                ctx.globals().remove(CSS_GLOBAL)?;
                let declaration = default_export(&namespace)?.get::<_, Value>("declaration")?;
                Ok((
                    Persistent::save(&ctx, namespace),
                    json_of(&ctx, declaration)?,
                ))
            })();
            evaluated.map_err(|error| classify(&ctx, error, &modules, &deadline))
        })?;
        Ok(Self {
            namespace,
            context,
            modules,
            deadline,
            declaration,
        })
    }

    pub fn call(&mut self, export: &str, args: &[Json]) -> Result<Json, AppError> {
        self.run(|ctx, namespace| {
            let start = match export.contains('.') {
                true => default_export(&namespace)?,
                false => namespace,
            };
            let value = export
                .split('.')
                .try_fold(start.into_value(), |value, part| {
                    let undefined = Value::new_undefined(ctx.clone());
                    value
                        .into_object()
                        .map_or(Ok(undefined), |object| object.get(part))
                })?;
            let Some(function) = value.into_function() else {
                return Err(throw(
                    ctx,
                    format!("the App has no function export named {export}"),
                ));
            };
            let args: Vec<Value> = ctx
                .json_parse(serde_json::to_string(args).expect("JSON serializes"))?
                .get()?;
            let result: Value = function.call((Rest(args),))?;
            if result.is_promise() {
                return Err(throw(
                    ctx,
                    format!("{export} returned a Promise; App exports return JSON values"),
                ));
            }
            Ok(result)
        })
    }

    pub fn view(&mut self, method: &str, args: Json) -> Result<Json, AppError> {
        if method != "mount" {
            self.deadline.set(cpu_deadline());
        }
        self.run(|ctx, namespace| {
            let args: Vec<Value> = match method {
                "mount" => vec![default_export(&namespace)?.into_value()],
                _ => ctx.json_parse(args.to_string())?.get()?,
            };
            let api: Object = ctx.globals().get("__liquid_view")?;
            let rendered: Value = api.get::<_, Function>(method)?.call((Rest(args),))?;
            match rendered.as_promise() {
                Some(promise) => promise.finish(),
                None => Ok(rendered),
            }
        })
    }

    fn run(
        &self,
        body: impl for<'js> FnOnce(&Ctx<'js>, Object<'js>) -> rquickjs::Result<Value<'js>>,
    ) -> Result<Json, AppError> {
        self.context.with(|ctx| {
            let namespace = self.namespace.clone().restore(&ctx);
            let outcome = namespace.and_then(|namespace| json_of(&ctx, body(&ctx, namespace)?));
            outcome.map_err(|error| classify(&ctx, error, &self.modules, &self.deadline))
        })
    }
}

fn default_export<'js>(namespace: &Object<'js>) -> rquickjs::Result<Object<'js>> {
    let value: Value = namespace.get("default")?;
    value
        .into_object()
        .map_or_else(|| Object::new(namespace.ctx().clone()), Ok)
}

fn json_of<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> rquickjs::Result<Json> {
    let Some(text) = ctx.json_stringify(value)? else {
        return Ok(Json::Null);
    };
    serde_json::from_str(&text.to_string()?).map_err(|error| throw(ctx, error.to_string()))
}

fn throw(ctx: &Ctx<'_>, message: String) -> JsError {
    match message.into_js(ctx) {
        Ok(value) => ctx.throw(value),
        Err(error) => error,
    }
}

fn thread_cpu_nanos() -> u64 {
    let time = clock_gettime(ClockId::ThreadCPUTime);
    (time.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(time.tv_nsec as u64)
}

fn cpu_deadline() -> u64 {
    thread_cpu_nanos().saturating_add(CPU_TIME_LIMIT_MS * 1_000_000)
}

fn unavailable(error: JsError) -> AppError {
    worker(format!("the JavaScript engine is unavailable: {error}"))
}

fn classify(ctx: &Ctx<'_>, error: JsError, modules: &Modules, deadline: &Cell<u64>) -> AppError {
    let memory = format!("memory limit of {MEMORY_LIMIT_BYTES} bytes");
    let exceeded = |what: &str| limit(format!("App exceeded its {what}"));
    if thread_cpu_nanos() > deadline.get() {
        return exceeded(&format!("CPU time limit of {CPU_TIME_LIMIT_MS} ms"));
    }
    match error {
        JsError::Allocation => return exceeded(&memory),
        JsError::Exception => {}
        error => return run(error.to_string()),
    }
    let exception = ctx.catch();
    let field = |key: &str| match exception.as_object() {
        Some(object) => object
            .get::<_, Option<Coerced<String>>>(key)
            .ok()
            .flatten()
            .map(|text| text.0),
        None if key == "message" => Coerced::<String>::from_js(ctx, exception.clone())
            .ok()
            .map(|text| text.0),
        None => None,
    };
    let message = field("message").unwrap_or_default();
    if message.contains("out of memory") {
        return exceeded(&memory);
    }
    if message.contains("Maximum call stack size exceeded") {
        return exceeded(&format!("stack limit of {STACK_LIMIT_BYTES} bytes"));
    }
    let location = field("stack")
        .and_then(|stack| locate(&stack, modules))
        .unwrap_or_default();
    match field("name").filter(|name| !name.is_empty()) {
        Some(name) => run(format!("{location}{name}: {message}")),
        None => run(format!("{location}{message}")),
    }
}

fn locate(stack: &str, modules: &Modules) -> Option<String> {
    stack.lines().find_map(|frame| {
        let mut parts = frame.trim_end_matches(')').rsplitn(3, ':');
        let column: u32 = parts.next()?.parse().ok()?;
        let line: u32 = parts.next()?.parse().ok()?;
        let at = parts.next()?;
        let (name, built) = modules
            .iter()
            .filter(|(name, _)| {
                at.strip_suffix(name.as_str())
                    .is_some_and(|before| before.ends_with(['(', ' ']))
            })
            .max_by_key(|(name, _)| name.len())?;
        let map = oxc_sourcemap::SourceMap::from_json_string(&built.map).ok()?;
        let token = map.lookup_token(
            &map.generate_lookup_table(),
            line.checked_sub(1)?,
            column.checked_sub(1)?,
        )?;
        Some(format!(
            "{name}:{}:{}: ",
            token.get_src_line() + 1,
            token.get_src_col() + 1
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_on_a_new_engine_shares_the_cpu_budget_its_evaluation_started() {
        let code = "export function spin() { for (let i = 0; i < 1e6; i++); }".to_owned();
        let built = Rc::new(crate::transform::Built {
            code,
            ..Default::default()
        });
        let modules = Rc::new(Modules::from([("app.ts".to_owned(), built)]));
        let channel = Channel::new(std::io::empty(), std::io::sink());
        let mut engine = Engine::new(modules, "app.ts", Rc::new(RefCell::new(channel))).unwrap();
        engine.deadline.set(thread_cpu_nanos() - 1);
        let error = engine.call("spin", &[]).unwrap_err();
        assert_eq!(error.kind(), crate::AppErrorKind::Limit);
    }
}
