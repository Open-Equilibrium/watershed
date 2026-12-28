use crate::{AppError, AppSource, css, error::build as build_error, is_asset, names};
use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_diagnostics::Diagnostic;
use oxc_parser::{ParseOptions, Parser, ParserReturn};
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::{SourceType, Span};
use oxc_syntax::module_record::{ExportExportName, ImportImportName, ModuleRecord};
use oxc_transformer::{JsxOptions, JsxRuntime, TransformOptions, Transformer};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
    sync::OnceLock,
};

pub const SDK_MODULE: &str = "liquid:app";
const SDK_SOURCE: &str = concat!(
    include_str!("sdk/markup.js"),
    include_str!("sdk/data.js"),
    include_str!("sdk/editable.js"),
    include_str!("sdk/view.js"),
    include_str!("sdk/hooks.js"),
    include_str!("sdk/timers.js"),
    include_str!("sdk/values.js"),
    include_str!("sdk/parts.js"),
    include_str!("sdk/fields.js"),
    include_str!("sdk/forms.js"),
    include_str!("sdk/files.js"),
    include_str!("sdk/layers.js"),
    include_str!("sdk/events.js"),
    include_str!("sdk/looks.js"),
    include_str!("sdk/find.js"),
    include_str!("sdk/elements.js"),
    include_str!("sdk/states.js"),
    include_str!("sdk/canvas.js"),
    include_str!("sdk/window.js"),
);
const LOCALES: &str = concat!(
    include_str!("sdk/locales.js"),
    include_str!("sdk/patterns.js"),
    include_str!("sdk/intl.js"),
);

const ORDER: &str = concat!(include_str!("sdk/order.js"), include_str!("sdk/collate.js"));
const FINDING: &str = "FINDS.ids = true;\n";

pub type Modules = BTreeMap<String, Rc<Built>>;

#[derive(Clone, Debug)]
pub struct Import {
    pub name: String,
    pub at: usize,
    pub bound: bool,
    pub erased: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Built {
    pub code: String,
    pub map: String,
    pub imports: Vec<Import>,
}

pub fn sdk_for(modules: &Modules) -> Cow<'static, str> {
    let speaks = |built: &Rc<Built>| built.code.contains("toLocale") || built.code.contains("Intl");
    let sorts = |built: &Rc<Built>| {
        ["localeCompare", "Collator"]
            .iter()
            .any(|name| built.code.contains(name))
    };
    let finds = |built: &Rc<Built>| built.code.contains("getElementById");
    let sorted = modules.values().any(sorts);
    let mut parts = vec![SDK_SOURCE];
    if sorted || modules.values().any(speaks) {
        parts.push(LOCALES);
    }
    if sorted {
        parts.push(ORDER);
    }
    if modules.values().any(finds) {
        parts.push(FINDING);
    }
    let sought = modules.values().flat_map(|built| selectors(&built.code));
    let sought = sought.map(|text| format!("finds({});\n", serde_json::json!(text)));
    let sought: String = sought.collect::<BTreeSet<_>>().into_iter().collect();
    parts.push(&sought);
    match parts.len() {
        2 if sought.is_empty() => Cow::Borrowed(SDK_SOURCE),
        _ => Cow::Owned(parts.concat()),
    }
}

fn selectors(code: &str) -> Vec<Option<String>> {
    [".querySelectorAll(", ".querySelector(", ".closest("]
        .iter()
        .flat_map(|call| code.split(call).skip(1))
        .map(literal)
        .collect()
}

fn literal(given: &str) -> Option<String> {
    let given = given.trim_start();
    let quote = given.chars().next().filter(|mark| "\"'`".contains(*mark))?;
    let inner = &given[1..given[1..].find(quote)? + 1];
    (!inner.contains('\\') && !inner.contains("${")).then(|| inner.to_owned())
}

fn parse<'a>(allocator: &'a Allocator, source: &'a str, kind: SourceType) -> ParserReturn<'a> {
    Parser::new(allocator, source, kind)
        .with_options(ParseOptions {
            build_module_record: true,
            ..ParseOptions::default()
        })
        .parse()
}

fn record<'p, 'a>(parsed: &'p ParserReturn<'a>) -> &'p ModuleRecord<'a> {
    let record = parsed.module_record.as_ref();
    record.expect("the parser is told to build the module record")
}

fn sdk_exports() -> &'static BTreeSet<String> {
    static EXPORTS: OnceLock<BTreeSet<String>> = OnceLock::new();
    EXPORTS.get_or_init(|| {
        let allocator = Allocator::default();
        let parsed = parse(&allocator, SDK_SOURCE, SourceType::mjs());
        let entries = record(&parsed).local_export_entries.iter();
        entries
            .filter_map(|entry| match &entry.export_name {
                ExportExportName::Name(name) => Some(name.name.to_string()),
                _ => None,
            })
            .collect()
    })
}

fn named(path: &str) -> Built {
    Built {
        code: format!("export default {};", serde_json::json!(path)),
        ..Built::default()
    }
}

pub fn build(path: &str, source: &str) -> Result<Built, AppError> {
    if path.ends_with(".css") {
        let found = css::imports(source)
            .map_err(|failure| error_at(path, source, failure.offset, &failure.message))?;
        let imports = found.files.into_iter().map(|(name, at)| Import {
            name,
            at,
            bound: false,
            erased: false,
        });
        return Ok(Built {
            imports: imports.collect(),
            ..Built::default()
        });
    }
    if css::is_asset(path) {
        css::parse_svg(source).map_err(|message| build_error(format!("{path}: {message}")))?;
        return Ok(named(path));
    }
    let fail = |offset: u32, message: &str| -> Result<Built, AppError> {
        Err(error_at(path, source, offset as usize, message))
    };
    let source_type = SourceType::from_path(path).unwrap_or_default();
    let allocator = Allocator::default();
    let parsed = parse(&allocator, source, source_type);
    let record = record(&parsed);
    if let Some(diagnostic) = parsed.diagnostics.first() {
        return Err(located(path, source, diagnostic));
    }
    if let Some(dynamic) = record.dynamic_imports.first() {
        let message = "import() is not supported in Apps; import the file statically";
        return fail(dynamic.span.start, message);
    }
    for entry in record
        .import_entries
        .iter()
        .filter(|entry| entry.module_request.name == SDK_MODULE && !entry.is_type)
    {
        match &entry.import_name {
            ImportImportName::Name(name) if !sdk_exports().contains(name.name.as_str()) => {
                return fail(
                    name.span.start,
                    &format!(
                        "{SDK_MODULE} has no export named {}; {}",
                        name.name,
                        names::instead(&name.name)
                    ),
                );
            }
            ImportImportName::Default(_) => {
                return fail(
                    entry.statement_span.start,
                    &format!(
                        "{SDK_MODULE} has no default export; write import {{ useState }} from \"{SDK_MODULE}\""
                    ),
                );
            }
            _ => {}
        }
    }
    let bound = |at: Span| {
        let mut entries = record.import_entries.iter();
        entries.any(|entry| entry.statement_span == at)
    };
    let mut imports: Vec<Import> = record
        .requested_modules
        .iter()
        .flat_map(|(specifier, requests)| {
            requests.iter().map(|request| Import {
                name: specifier.to_string(),
                at: request.span.start as usize,
                bound: bound(request.statement_span),
                erased: request.is_type,
            })
        })
        .collect();
    imports.sort_by_key(|import| import.at);
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new()
        .build(&program)
        .semantic
        .into_scoping();
    let (factory, fragment) = (
        unused_name(&scoping, "h"),
        unused_name(&scoping, "Fragment"),
    );
    let mut options = TransformOptions::default();
    options.typescript.only_remove_type_imports = true;
    options.jsx = JsxOptions {
        runtime: JsxRuntime::Classic,
        pragma: Some(factory.clone()),
        pragma_frag: Some(fragment.clone()),
        ..JsxOptions::enable()
    };
    let transformed = Transformer::new(&allocator, Path::new(path), &options)
        .build_with_scoping(scoping, &mut program);
    if let Some(diagnostic) = transformed.diagnostics.first() {
        return Err(located(path, source, diagnostic));
    }
    let source_map_path = Some(Path::new(path).to_path_buf());
    let generated = Codegen::new()
        .with_options(CodegenOptions {
            source_map_path,
            ..CodegenOptions::default()
        })
        .build(&program);
    let mut code = generated.code;
    if source_type.is_jsx() {
        code += &format!(
            "\nimport {{ h as {factory}, Fragment as {fragment} }} from \"{SDK_MODULE}\";\n"
        );
    }
    let map = generated
        .map
        .map(|map| map.to_json_string())
        .unwrap_or_default();
    Ok(Built { code, map, imports })
}

pub fn link(
    app: &AppSource,
    mut build: impl FnMut(&str, &str) -> Result<Rc<Built>, AppError>,
) -> Result<Modules, AppError> {
    let mut modules = Modules::new();
    for name in app.texts.keys().chain(app.assets.keys()) {
        if !is_app_file(name) {
            let message = format!(
                "{name}: Apps hold .ts, .tsx, .js, .css, .png, .jpg, .gif, .webp, .svg, .woff2, .woff, .ttf and .otf files at relative paths"
            );
            return Err(build_error(message));
        }
    }
    for (name, source) in &app.texts {
        if is_asset(name) {
            return Err(build_error(format!(
                "{name}: a picture or font is a file, not text; add it with liq app draft write <app> {name} --file <file>"
            )));
        }
        modules.insert(name.clone(), build(name, source)?);
    }
    if let Some(name) = app.assets.keys().find(|name| !is_asset(name)) {
        let message = format!("{name}: only a picture or font is kept as a file");
        return Err(build_error(message));
    }
    let assets = app.assets.keys();
    modules.extend(assets.map(|name| (name.clone(), Rc::new(named(name)))));
    for (name, built) in &modules {
        for import in &built.imports {
            let specifier = &import.name;
            let fail = |message: &str| Err(error_at(name, &app.texts[name], import.at, message));
            let file = resolve(|file| modules.contains_key(file), name, specifier);
            let file = file.filter(|file| !name.ends_with(".css") || file.ends_with(".css"));
            if import.bound && file.as_ref().is_some_and(|file| file.ends_with(".css")) {
                return fail(
                    "a stylesheet exports nothing; write import \"./styles.css\" and use className=\"card\"",
                );
            }
            if file.is_none() {
                let instead = if names::is_react(specifier) {
                    format!("import useState and the other names from \"{SDK_MODULE}\"")
                } else {
                    "Apps import only their own files".to_owned()
                };
                let message =
                    format!("'{specifier}' is not an App file or '{SDK_MODULE}'; {instead}");
                return fail(&message);
            }
        }
    }
    Ok(modules)
}

fn is_app_file(name: &str) -> bool {
    let relative = !name.split('/').any(|part| matches!(part, "" | "." | ".."));
    let typed = [".ts", ".tsx", ".js", ".css"]
        .iter()
        .any(|ext| name.ends_with(ext));
    let typed = typed || css::is_asset(name);
    relative && typed && !name.contains('\\')
}

pub fn resolve(has: impl Fn(&str) -> bool, importer: &str, specifier: &str) -> Option<String> {
    if specifier == SDK_MODULE {
        return Some(SDK_MODULE.to_owned());
    }
    if !specifier.starts_with("./") && !specifier.starts_with("../") {
        return None;
    }
    let mut parts: Vec<&str> = importer.split('/').collect();
    parts.pop();
    for segment in specifier.split('/') {
        match segment {
            "." => {}
            ".." => _ = parts.pop()?,
            segment => parts.push(segment),
        }
    }
    let base = parts.join("/");
    ["", ".ts", ".tsx", ".js"]
        .into_iter()
        .map(|extension| format!("{base}{extension}"))
        .find(|file| has(file))
}

fn located(path: &str, source: &str, diagnostic: &oxc_diagnostics::OxcDiagnostic) -> AppError {
    let offset = diagnostic
        .labels()
        .first()
        .map_or(0, |label| label.offset() as usize);
    error_at(path, source, offset, &diagnostic.to_string())
}

pub fn stylesheets(modules: &Modules, entry: &str) -> Result<Vec<css::Placed>, AppError> {
    let found = css::in_order(imported(modules, entry), |name| {
        let imports = modules.get(name).map(|built| built.imports.as_slice());
        let imports = imports.unwrap_or_default().iter();
        imports
            .filter_map(|import| resolve(|file| modules.contains_key(file), name, &import.name))
            .collect()
    });
    let known: BTreeSet<&str> = found.iter().map(|sheet| sheet.name.as_str()).collect();
    let forgotten = modules
        .keys()
        .find(|name| name.ends_with(".css") && !known.contains(name.as_str()));
    match forgotten {
        Some(name) => Err(build_error(format!(
            "{name}: no file imports it; write import \"./{name}\" in {entry}"
        ))),
        None => Ok(found),
    }
}

fn imported(modules: &Modules, entry: &str) -> Vec<String> {
    let (mut seen, mut found) = (BTreeSet::new(), Vec::new());
    let mut open = vec![entry.to_owned()];
    while let Some(name) = open.pop() {
        if seen.contains(&name) {
            continue;
        }
        seen.insert(name.clone());
        if name.ends_with(".css") {
            found.push(name);
            continue;
        }
        let imports = modules.get(&name).map(|built| built.imports.as_slice());
        let imports = imports.unwrap_or_default().iter().rev();
        let imports = imports.filter(|import| !import.erased);
        open.extend(
            imports.filter_map(|import| {
                resolve(|file| modules.contains_key(file), &name, &import.name)
            }),
        );
    }
    found
}

pub(crate) fn error_at(path: &str, source: &str, offset: usize, message: &str) -> AppError {
    build_error(format!("{}: {message}", place(path, source, offset)))
}

fn place(path: &str, source: &str, offset: usize) -> String {
    let prefix = source.get(..offset).unwrap_or(source);
    let line = prefix.matches('\n').count() + 1;
    let last = prefix.rsplit('\n').next().unwrap_or(prefix);
    let column = last.chars().count() + 1;
    format!("{path}:{line}:{column}")
}

fn unused_name(scoping: &Scoping, name: &str) -> String {
    let known: BTreeSet<&str> = scoping.symbol_names().collect();
    let mut candidate = name.to_owned();
    let mut taken = 0;
    while known.contains(candidate.as_str()) {
        taken += 1;
        candidate = format!("__liquid_{name}_{taken}");
    }
    candidate
}
