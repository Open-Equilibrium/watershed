use crate::{
    AppError, AppErrorKind,
    sdk::{JSX_FACTORY, JSX_FRAGMENT, SDK_EXPORTS, SDK_MODULE},
};
use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_diagnostics::{Diagnostic, OxcDiagnostic};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_syntax::module_record::ImportImportName;
use oxc_transformer::{JsxOptions, JsxRuntime, TransformOptions, Transformer};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Built {
    pub code: String,
    pub map: String,
    pub imports: Vec<Import>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub specifier: String,
    pub line: u32,
    pub column: u32,
}

impl Built {
    pub fn weight(&self) -> usize {
        self.code.len()
            + self.map.len()
            + self
                .imports
                .iter()
                .map(|import| import.specifier.len() + 8)
                .sum::<usize>()
    }
}

pub fn build(path: &str, source: &str) -> Result<Built, AppError> {
    let source_type = SourceType::from_path(path).unwrap_or_default();
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(diagnostic) = parsed.diagnostics.first() {
        return Err(located(path, source, diagnostic));
    }
    if let Some(dynamic) = parsed.module_record.dynamic_imports.first() {
        return Err(error_at(
            path,
            source,
            dynamic.span.start as usize,
            "import() is not supported in Apps; import the file statically",
        ));
    }
    for entry in &parsed.module_record.import_entries {
        if entry.module_request.name.as_str() != SDK_MODULE {
            continue;
        }
        let missing = match &entry.import_name {
            ImportImportName::Name(name) if !SDK_EXPORTS.contains(&name.name.as_str()) => Some((
                name.span.start,
                format!("{SDK_MODULE} has no export named {}", name.name),
            )),
            ImportImportName::Default(_) => Some((
                entry.statement_span.start,
                format!("{SDK_MODULE} has no default export"),
            )),
            _ => None,
        };
        if let Some((offset, message)) = missing {
            return Err(error_at(path, source, offset as usize, &message));
        }
    }
    let mut imports: Vec<Import> = parsed
        .module_record
        .requested_modules
        .iter()
        .flat_map(|(specifier, requests)| {
            requests.iter().map(move |request| {
                let (line, column) = position(source, request.span.start as usize);
                Import {
                    specifier: specifier.as_str().to_owned(),
                    line,
                    column,
                }
            })
        })
        .collect();
    imports.sort_by_key(|import| (import.line, import.column));

    let parsed_names: Vec<String> = parsed
        .module_record
        .import_entries
        .iter()
        .map(|entry| entry.local_name.name.as_str().to_owned())
        .collect();
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new()
        .build(&program)
        .semantic
        .into_scoping();
    let mut options = TransformOptions::default();
    options.typescript.only_remove_type_imports = true;
    options.jsx = JsxOptions {
        runtime: JsxRuntime::Classic,
        pragma: Some(JSX_FACTORY.into()),
        pragma_frag: Some(JSX_FRAGMENT.into()),
        ..JsxOptions::enable()
    };
    let transformed = Transformer::new(&allocator, Path::new(path), &options)
        .build_with_scoping(scoping, &mut program);
    if let Some(diagnostic) = transformed.diagnostics.first() {
        return Err(located(path, source, diagnostic));
    }
    let generated = Codegen::new()
        .with_options(CodegenOptions {
            source_map_path: Some(Path::new(path).to_path_buf()),
            ..CodegenOptions::default()
        })
        .build(&program);
    let mut code = generated.code;
    if source_type.is_jsx() {
        let imported: Vec<&str> = parsed_names.iter().map(String::as_str).collect();
        let missing: Vec<&str> = [JSX_FACTORY, JSX_FRAGMENT]
            .into_iter()
            .filter(|name| !imported.contains(name))
            .collect();
        if !missing.is_empty() {
            code.push_str(&format!(
                "\nimport {{ {} }} from \"{SDK_MODULE}\";\n",
                missing.join(", ")
            ));
        }
    }
    Ok(Built {
        code,
        map: generated
            .map
            .map_or_else(String::new, |map| map.to_json_string()),
        imports,
    })
}

pub fn is_app_file(name: &str) -> bool {
    !name.starts_with('/')
        && !name.contains('\\')
        && name
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
        && [".ts", ".tsx", ".js"]
            .iter()
            .any(|extension| name.ends_with(extension))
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
            ".." => {
                parts.pop()?;
            }
            segment => parts.push(segment),
        }
    }
    let base = parts.join("/");
    [
        base.clone(),
        format!("{base}.ts"),
        format!("{base}.tsx"),
        format!("{base}.js"),
    ]
    .into_iter()
    .find(|candidate| has(candidate))
}

pub(crate) fn position(source: &str, offset: usize) -> (u32, u32) {
    let prefix = source.get(..offset).unwrap_or(source);
    let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
    let line = prefix.matches('\n').count() + 1;
    let column = prefix[line_start..].chars().count() + 1;
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(column).unwrap_or(u32::MAX),
    )
}

fn located(path: &str, source: &str, diagnostic: &OxcDiagnostic) -> AppError {
    let offset = diagnostic
        .labels()
        .first()
        .map_or(0, |label| label.offset() as usize);
    error_at(path, source, offset, &diagnostic.to_string())
}

pub(crate) fn error_at(path: &str, source: &str, offset: usize, message: &str) -> AppError {
    let (line, column) = position(source, offset);
    AppError::new(
        AppErrorKind::Build,
        format!("{path}:{line}:{column}: {message}"),
    )
}
