mod common;

use common::{error_of, exchange, files, load};

#[test]
fn a_type_or_jsx_syntax_error_names_its_file_and_line_at_build_time() {
    let cases = [
        ("app.ts", "export const a: = 1;\n", "app.ts:1:"),
        (
            "view.tsx",
            "import { h } from \"liquid:app\";\nexport const view = <p>hi</p;\n",
            "view.tsx:2:",
        ),
    ];
    for (name, source, prefix) in cases {
        let responses = exchange(&[load(name, &files(&[(name, source)]))]);
        let (kind, message) = error_of(&responses[0]);
        assert_eq!(kind, "build");
        assert!(message.starts_with(prefix), "{message}");
    }
}

#[test]
fn an_import_outside_the_app_fails_at_its_file_and_line() {
    let cases = [
        (
            "app.ts",
            "export const a = 1;\nimport x from \"lodash\";\n",
            "app.ts:2:",
        ),
        (
            "app.ts",
            "import fs from \"node:fs\";\nexport const a = fs;\n",
            "app.ts:1:",
        ),
        (
            "app.ts",
            "import * as std from \"std\";\nexport const a = std;\n",
            "app.ts:1:",
        ),
        (
            "app.ts",
            "\nimport y from \"/etc/hosts\";\nexport const a = y;\n",
            "app.ts:2:",
        ),
        (
            "app.ts",
            "export const a = 1;\nimport z from \"./missing\";\n",
            "app.ts:2:",
        ),
        (
            "app.ts",
            "export const load = () => import(\"./lib\");\n",
            "app.ts:1:",
        ),
        (
            "app.ts",
            "import { nope } from \"liquid:app\";\nexport const a = nope;\n",
            "app.ts:1:",
        ),
        (
            "app.ts",
            "export const a = 1;\nimport def from \"liquid:app\";\n",
            "app.ts:2:",
        ),
    ];
    for (name, source, prefix) in cases {
        let responses = exchange(&[load(name, &files(&[(name, source)]))]);
        let (kind, message) = error_of(&responses[0]);
        assert_eq!(kind, "build", "{source}");
        assert!(message.starts_with(prefix), "{message}");
    }
}

#[test]
fn rebuilding_unchanged_files_hits_the_cache_and_only_changed_files_rebuild() {
    let app = files(&[
        (
            "app.ts",
            "import { add } from \"./lib\";\nexport const one = () => add(0, 1);\n",
        ),
        (
            "lib.ts",
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        ),
    ]);
    let changed = files(&[
        (
            "app.ts",
            "import { add } from \"./lib\";\nexport const one = () => add(0, 1);\n",
        ),
        (
            "lib.ts",
            "export function add(a: number, b: number): number {\n  return a + b + 0;\n}\n",
        ),
    ]);
    let responses = exchange(&[
        load("app.ts", &app),
        load("app.ts", &app),
        load("app.ts", &changed),
    ]);
    assert_eq!(
        responses[0],
        serde_json::json!({"status": "loaded", "rebuilt": 2})
    );
    assert_eq!(
        responses[1],
        serde_json::json!({"status": "loaded", "rebuilt": 0})
    );
    assert_eq!(
        responses[2],
        serde_json::json!({"status": "loaded", "rebuilt": 1})
    );
}

#[test]
fn a_file_outside_the_app_formats_or_an_escaping_path_or_a_missing_entry_is_refused() {
    let not_an_app_file = exchange(&[load(
        "app.ts",
        &files(&[("app.ts", "export const a = 1;\n"), ("notes.md", "text\n")]),
    )]);
    let (kind, message) = error_of(&not_an_app_file[0]);
    assert_eq!(kind, "build");
    assert!(message.starts_with("notes.md: Apps hold"), "{message}");

    let escaping = exchange(&[load(
        "app.ts",
        &files(&[(
            "app.ts",
            "import s from \"../secret\";\nexport const a = s;\n",
        )]),
    )]);
    let (kind, message) = error_of(&escaping[0]);
    assert_eq!(kind, "build");
    assert!(message.starts_with("app.ts:1:"), "{message}");

    let missing_entry = exchange(&[load(
        "main.ts",
        &files(&[("app.ts", "export const a = 1;\n")]),
    )]);
    assert_eq!(
        error_of(&missing_entry[0]),
        ("build", "the App has no entry file main.ts")
    );
}
