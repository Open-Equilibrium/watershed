use crate::{
    AppError, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES,
    bridge::Channel,
    canvas, css,
    error::{build, worker},
    fault::Faults,
    transform::{Modules, SDK_MODULE, resolve, sdk_for},
};
use rquickjs::{
    ArrayBuffer, Context, Ctx, Error as JsError, Function, IntoJs, Module, Object, Persistent,
    Runtime, Value,
    loader::{ImportAttributes, Loader, Resolver},
    module::{Declared, WriteOptions},
    prelude::{List, Rest},
};
use serde_json::Value as Json;
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};

const HOST_GLOBAL: &str = "__liquid_host";
const CSS_GLOBAL: &str = "__liquid_css";
const COLOUR_GLOBAL: &str = "__liquid_colour";
const PIXELS_GLOBAL: &str = "__liquid_pixels";
const FILE_GLOBAL: &str = "__liquid_file";
const COLLECT_GLOBAL: &str = "__liquid_collect";
const KANJI_GLOBAL: &str = "__liquid_kanji";

fn kanji() -> String {
    let row = |row| (0xa1..=0xfe).flat_map(move |cell| [row, cell]);
    let rows: Vec<u8> = (0xb0..=0xf4).flat_map(row).collect();
    let (text, _) = encoding_rs::EUC_JP.decode_without_bom_handling(&rows);
    text.replace(char::REPLACEMENT_CHARACTER, "")
}

#[derive(Clone)]
pub struct Program {
    pub modules: Rc<Modules>,
    sdk: Rc<OnceCell<Option<Vec<u8>>>>,
}

impl Program {
    pub fn new(modules: Modules) -> Self {
        Self {
            modules: Rc::new(modules),
            sdk: Rc::default(),
        }
    }

    fn compile(&self) {
        self.sdk
            .get_or_init(|| compiled(&sdk_for(&self.modules)).ok());
    }

    fn sdk<'js>(&self, ctx: &Ctx<'js>) -> rquickjs::Result<Module<'js, Declared>> {
        match self.sdk.get() {
            Some(Some(compiled)) => unsafe { Module::load(ctx.clone(), compiled) },
            _ => Module::declare(ctx.clone(), SDK_MODULE, sdk_for(&self.modules).as_ref()),
        }
    }
}

fn compiled(sdk: &str) -> rquickjs::Result<Vec<u8>> {
    let context = Context::full(&Runtime::new()?)?;
    context.with(|ctx| Module::declare(ctx, SDK_MODULE, sdk)?.write(WriteOptions::default()))
}

impl Resolver for Program {
    fn resolve(
        &mut self,
        _: &Ctx<'_>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'_>>,
    ) -> rquickjs::Result<String> {
        resolve(|file| self.modules.contains_key(file), base, name)
            .ok_or_else(|| JsError::new_resolving(base, name))
    }
}

impl Loader for Program {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        match self.modules.get(name) {
            Some(built) => Module::declare(ctx.clone(), name, built.code.as_str()),
            None if name == SDK_MODULE => self.sdk(ctx),
            None => Err(JsError::new_loading(name)),
        }
    }
}

pub struct Engine {
    namespace: Persistent<Object<'static>>,
    context: Context,
    faults: Faults,
    pub given: Rc<RefCell<Vec<u8>>>,
    pub declaration: Json,
}

impl Engine {
    pub fn new(
        program: &Program,
        entry: &str,
        channel: Rc<RefCell<Channel>>,
    ) -> Result<Self, AppError> {
        let code = program
            .modules
            .get(entry)
            .ok_or_else(|| build(format!("the App has no entry file {entry}")))?;
        program.compile();
        let runtime = Runtime::new().map_err(unavailable)?;
        runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
        runtime.set_max_stack_size(STACK_LIMIT_BYTES);
        let faults = Faults::new(program.modules.clone(), entry.ends_with(".tsx"));
        let (expiring, tracking) = (faults.clone(), faults.clone());
        runtime.set_interrupt_handler(Some(Box::new(move || expiring.expired())));
        runtime.set_host_promise_rejection_tracker(Some(Box::new(
            move |ctx, promise, reason, handled| tracking.track(&ctx, &promise, &reason, handled),
        )));
        runtime.set_loader(program.clone(), program.clone());
        let context = Context::full(&runtime).map_err(unavailable)?;
        let given: Rc<RefCell<Vec<u8>>> = Rc::default();
        let hand = given.clone();
        let (namespace, declaration) = context.with(|ctx| {
            let evaluated = (|| -> rquickjs::Result<_> {
                let host = Function::new(ctx.clone(), move |request: String| {
                    channel.borrow_mut().reply(&request)
                })?;
                ctx.globals().set(HOST_GLOBAL, host)?;
                let check =
                    Function::new(
                        ctx.clone(),
                        |name: String, value: String| match css::inline(&name, &value) {
                            Ok(skipped) => skipped.map(|note| List((true, note))),
                            Err(problem) => Some(List((false, problem))),
                        },
                    )?;
                ctx.globals().set(CSS_GLOBAL, check)?;
                let named = Function::new(ctx.clone(), |text: String| {
                    css::colour(&text, false).map(|argb| format!("#{:06x}", argb & 0xff_ffff))
                })?;
                ctx.globals().set(COLOUR_GLOBAL, named)?;
                let pixels = Function::new(ctx.clone(), |pixels: String| {
                    canvas::packed(&pixels.chars().map(|part| part as u8).collect::<Vec<_>>())
                })?;
                ctx.globals().set(PIXELS_GLOBAL, pixels)?;
                let file = Function::new(ctx.clone(), handing(hand))?;
                ctx.globals().set(FILE_GLOBAL, file)?;
                let collect = Function::new(ctx.clone(), |ctx: Ctx<'_>| ctx.run_gc())?;
                ctx.globals().set(COLLECT_GLOBAL, collect)?;
                ctx.globals()
                    .set(KANJI_GLOBAL, Function::new(ctx.clone(), kanji)?)?;
                let (module, promise) =
                    Module::declare(ctx.clone(), entry, code.code.as_str())?.eval()?;
                promise.finish::<()>()?;
                let namespace = module.namespace()?;
                ctx.globals().remove(HOST_GLOBAL)?;
                ctx.globals().remove(CSS_GLOBAL)?;
                ctx.globals().remove(COLOUR_GLOBAL)?;
                ctx.globals().remove(PIXELS_GLOBAL)?;
                ctx.globals().remove(FILE_GLOBAL)?;
                ctx.globals().remove(COLLECT_GLOBAL)?;
                ctx.globals().remove(KANJI_GLOBAL)?;
                let declaration = default_export(&namespace)?.get::<_, Value>("declaration")?;
                Ok((
                    Persistent::save(&ctx, namespace),
                    json_of(&ctx, declaration)?,
                ))
            })();
            evaluated.map_err(|error| faults.classify(&ctx, error))
        })?;
        Ok(Self {
            namespace,
            context,
            faults,
            given,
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

    pub fn renew(&self) {
        self.faults.renew();
    }

    pub fn mount(&self) -> Result<(), AppError> {
        let mounted = self.run(|ctx, namespace| {
            let view = default_export(&namespace)?.into_value();
            api(ctx, "mount")?.call((view,))
        });
        mounted.map(drop)
    }

    pub fn ask(&self, method: &str, args: &Json) -> Result<Json, AppError> {
        self.run(|ctx, _| invoke(ctx, method, args))
    }

    pub fn act(&self, method: &str, args: &Json) -> Result<Json, AppError> {
        let answer = self.run(|ctx, _| {
            let answer = invoke(ctx, method, args)?;
            match ctx.drain_jobs() {
                Ok(()) => Ok(answer),
                Err(error) => Err(ctx.throw(error.into_value(ctx)?)),
            }
        });
        let rejected = self.faults.rejection();
        answer.and_then(|answer| rejected.map_or(Ok(answer), Err))
    }

    fn run(
        &self,
        body: impl for<'js> FnOnce(&Ctx<'js>, Object<'js>) -> rquickjs::Result<Value<'js>>,
    ) -> Result<Json, AppError> {
        self.context.with(|ctx| {
            let namespace = self.namespace.clone().restore(&ctx);
            let outcome = namespace.and_then(|namespace| json_of(&ctx, body(&ctx, namespace)?));
            outcome.map_err(|error| self.faults.classify(&ctx, error))
        })
    }
}

fn handing(
    given: Rc<RefCell<Vec<u8>>>,
) -> impl for<'js> Fn(Ctx<'js>, bool) -> rquickjs::Result<Value<'js>> {
    move |ctx, text| content(&ctx, given.take(), text)
}

fn content<'js>(ctx: &Ctx<'js>, bytes: Vec<u8>, text: bool) -> rquickjs::Result<Value<'js>> {
    if !text {
        return ArrayBuffer::new(ctx.clone(), bytes)?.into_js(ctx);
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    String::from_utf8_lossy(bytes).into_js(ctx)
}

fn api<'js>(ctx: &Ctx<'js>, method: &str) -> rquickjs::Result<Function<'js>> {
    let api: Object = ctx.globals().get("__liquid_view")?;
    api.get(method)
}

fn invoke<'js>(ctx: &Ctx<'js>, method: &str, args: &Json) -> rquickjs::Result<Value<'js>> {
    let args: Vec<Value> = ctx.json_parse(args.to_string())?.get()?;
    api(ctx, method)?.call((Rest(args),))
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

fn unavailable(error: JsError) -> AppError {
    worker(format!("the JavaScript engine is unavailable: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppSource, transform};

    const FAILING: &str = r#"import { app, query, table, text } from "liquid:app";

const items = table("Items", { title: text() });
export default app({
  tables: { items },
  queries: {
    own: query(() => {
      const row = undefined;
      return row.title;
    }),
    inner: query((db) => {
      const missing = undefined;
      return db.table(missing);
    }),
    stack: query((db) => {
      try {
        return db.table(undefined);
      } catch (error) {
        return error.stack;
      }
    }),
    fine: query(() => [1, 2].map((one) => one + 1)),
  },
  actions: {},
});
"#;

    fn program(text: &str) -> Program {
        let mut source = AppSource::default();
        source.texts.insert("app.ts".to_owned(), text.to_owned());
        let build = |name: &str, text: &str| transform::build(name, text).map(Rc::new);
        Program::new(transform::link(&source, build).unwrap())
    }

    fn from_source(text: &str) -> Program {
        let program = program(text);
        program.sdk.set(None).unwrap();
        program
    }

    fn answers(program: &Program) -> Result<[Result<Json, AppError>; 4], AppError> {
        let channel = Channel::new(std::io::empty(), std::io::sink());
        let mut engine = Engine::new(program, "app.ts", Rc::new(RefCell::new(channel)))?;
        Ok(["own", "inner", "stack", "fine"]
            .map(|query| engine.call(&format!("queries.{query}"), &[])))
    }

    #[test]
    fn an_error_reads_the_same_from_the_compiled_sdk_as_from_its_source() {
        let expected = answers(&from_source(FAILING)).unwrap();
        let [own, inner, stack, fine] = &expected;
        let told = [own, inner].map(|failed| failed.as_ref().unwrap_err().message().to_owned());
        assert!(told[0].starts_with("app.ts:9:"), "{told:?}");
        assert!(told[1].starts_with("app.ts:13:"), "{told:?}");
        let stack = stack.as_ref().unwrap().as_str().unwrap();
        assert!(stack.contains("liquid:app:"), "{stack}");
        assert_eq!(fine.as_ref().unwrap(), &serde_json::json!([2, 3]));
        let program = program(FAILING);
        for _ in 0..3 {
            assert_eq!(answers(&program).unwrap(), expected);
            assert!(matches!(program.sdk.get(), Some(Some(_))));
        }
    }

    #[test]
    fn calls_run_from_source_after_the_sdk_did_not_compile() {
        assert!(compiled("export const = 1;").is_err());
        let expected = answers(&program(FAILING)).unwrap();
        let uncompiled = from_source(FAILING);
        for _ in 0..3 {
            assert_eq!(answers(&uncompiled).unwrap(), expected);
            assert!(matches!(uncompiled.sdk.get(), Some(None)));
        }
    }

    #[test]
    fn an_app_near_its_memory_limit_opens_the_same_each_time_and_as_from_source() {
        const PART: usize = 500_000;
        let filled = |bytes: usize| {
            let close = "\"".repeat(1_000_000);
            let mut app = String::new();
            let mut modules = Modules::new();
            let mut add = |name: String, code: String| {
                let built = transform::Built {
                    code,
                    ..Default::default()
                };
                modules.insert(name, Rc::new(built));
            };
            for (at, from) in (0..bytes).step_by(PART).enumerate() {
                let text = "y".repeat(PART.min(bytes - from));
                add(
                    format!("m{at}.js"),
                    format!("export const text{at} = \"{at}{text}\";"),
                );
                app += &format!("import \"./m{at}.js\";\n");
            }
            app += &format!(
                "{FAILING}\nexport const seek = (node) => [node.closest('{close}'), node.localeCompare(node)];"
            );
            add("app.ts".to_owned(), app);
            Program::new(modules)
        };
        let whole = compiled(&sdk_for(&filled(0).modules)).unwrap();
        let opens = |program: &Program| answers(program).is_ok();
        let plain = |bytes| {
            let program = filled(bytes);
            program.sdk.set(None).unwrap();
            program
        };
        let (mut fits, mut full) = (0, crate::MEMORY_LIMIT_BYTES);
        while full - fits > 20_000 {
            let middle = (fits + full) / 2;
            *(if opens(&plain(middle)) {
                &mut fits
            } else {
                &mut full
            }) = middle;
        }
        for bytes in (fits - 120_000..=fits + 160_000).step_by(40_000) {
            let program = filled(bytes);
            let first = opens(&program);
            assert_eq!(opens(&program), first, "{bytes} of {fits}");
            let kept = program.sdk.get().unwrap().as_ref().unwrap();
            assert!(*kept == whole, "{bytes} of {fits}: {} bytes", kept.len());
            assert!(first || !opens(&plain(bytes)), "{bytes} of {fits}");
        }
        assert!(opens(&filled(fits - 120_000)) && !opens(&filled(fits + 1_000_000)));
    }

    #[test]
    fn a_call_on_a_new_engine_shares_the_cpu_budget_its_evaluation_started() {
        let code = "export function spin() { for (let i = 0; i < 1e6; i++); }".to_owned();
        let built = Rc::new(crate::transform::Built {
            code,
            ..Default::default()
        });
        let program = Program::new(Modules::from([("app.ts".to_owned(), built)]));
        let channel = Channel::new(std::io::empty(), std::io::sink());
        let mut engine = Engine::new(&program, "app.ts", Rc::new(RefCell::new(channel))).unwrap();
        engine.faults.expire();
        let error = engine.call("spin", &[]).unwrap_err();
        assert_eq!(error.kind(), crate::AppErrorKind::Limit);
    }
}
