mod common;

use common::{call, error_of, exchange, files, load};
use liquid_app_runtime::{
    CPU_TIME_LIMIT_MS, MAX_WORKER_RESPONSE_BYTES, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES,
};
use serde_json::json;

#[test]
fn an_exported_function_returns_its_json_result_across_two_files() {
    let app = files(&[
        (
            "app.ts",
            "import { add } from \"./lib/math\";\nimport { h } from \"liquid:app\";\n\nexport function total(xs: number[]): number {\n  return xs.reduce((sum, x) => add(sum, x), 0);\n}\nexport function sdk(): string {\n  return typeof h;\n}\n",
        ),
        (
            "lib/math.ts",
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        ),
    ]);
    let responses = exchange(&[
        load("app.ts", &app),
        call("total", json!([[1, 2, 3]])),
        call("sdk", json!([])),
    ]);
    assert_eq!(responses[1], json!({"status": "value", "value": 6}));
    assert_eq!(
        responses[2],
        json!({"status": "value", "value": "function"})
    );
}

#[test]
fn a_thrown_error_names_the_file_and_the_line_the_author_wrote() {
    let app = files(&[(
        "app.ts",
        "interface Box {\n  n: number;\n}\n\nexport function boom(): never {\n  const box: Box = { n: 1 };\n  throw new Error(`n=${box.n}`);\n}\n",
    )]);
    let responses = exchange(&[load("app.ts", &app), call("boom", json!([]))]);
    let (kind, message) = error_of(&responses[1]);
    assert_eq!(kind, "run");
    assert!(message.starts_with("app.ts:7:"), "{message}");
    assert!(message.ends_with("Error: n=1"), "{message}");
}

#[test]
fn app_code_finds_no_fetch_require_process_std_or_os() {
    let app = files(&[(
        "app.ts",
        "export function probe(): string[] {\n  return [typeof fetch, typeof require, typeof process, typeof std, typeof os];\n}\n",
    )]);
    let responses = exchange(&[load("app.ts", &app), call("probe", json!([]))]);
    assert_eq!(
        responses[1],
        json!({"status": "value", "value": ["undefined", "undefined", "undefined", "undefined", "undefined"]})
    );
}

#[test]
fn each_resource_limit_stops_its_call_and_names_it() {
    let cases = [
        (
            "export function spin(): void {\n  while (true) {}\n}\n",
            "spin",
            json!([]),
            "CPU time limit",
            CPU_TIME_LIMIT_MS.to_string(),
        ),
        (
            "export function bomb(): number {\n  const parts: string[] = [];\n  while (true) parts.push(\"x\".repeat(1 << 20));\n  return parts.length;\n}\n",
            "bomb",
            json!([]),
            "memory limit",
            MEMORY_LIMIT_BYTES.to_string(),
        ),
        (
            "export function down(n: number): number {\n  return down(n + 1) + 1;\n}\n",
            "down",
            json!([0]),
            "stack limit",
            STACK_LIMIT_BYTES.to_string(),
        ),
    ];
    for (source, export, args, phrase, limit) in cases {
        let app = files(&[("app.ts", source)]);
        let responses = exchange(&[load("app.ts", &app), call(export, args)]);
        let (kind, message) = error_of(&responses[1]);
        assert_eq!(kind, "limit", "{export}");
        assert!(message.contains(phrase), "{export}: {message}");
        assert!(message.contains(&limit), "{export}: {message}");
    }
}

#[test]
fn a_result_over_the_message_cap_is_refused_and_the_worker_keeps_answering() {
    let app = files(&[(
        "app.ts",
        "export function big(): string {\n  return \"x\".repeat(1 << 20);\n}\nexport function ok(): number {\n  return 1;\n}\n",
    )]);
    let responses = exchange(&[
        load("app.ts", &app),
        call("big", json!([])),
        call("ok", json!([])),
    ]);
    let (kind, message) = error_of(&responses[1]);
    assert_eq!(kind, "limit");
    assert!(
        message.contains(&MAX_WORKER_RESPONSE_BYTES.to_string()),
        "{message}"
    );
    assert_eq!(responses[2], json!({"status": "value", "value": 1}));
}

#[test]
fn a_thrown_value_that_is_not_an_error_is_reported_as_text() {
    let app = files(&[(
        "app.ts",
        "export function plain(): void {\n  throw \"plain\";\n}\n",
    )]);
    let responses = exchange(&[load("app.ts", &app), call("plain", json!([]))]);
    assert_eq!(error_of(&responses[1]), ("run", "plain"));
}

#[test]
fn an_export_that_returns_nothing_gives_null() {
    let app = files(&[("app.ts", "export function nothing(): void {}\n")]);
    let responses = exchange(&[load("app.ts", &app), call("nothing", json!([]))]);
    assert_eq!(responses[1], json!({"status": "value", "value": null}));
}

#[test]
fn an_export_that_returns_a_promise_is_refused() {
    let app = files(&[(
        "app.ts",
        "export async function later(): Promise<number> {\n  return 1;\n}\n",
    )]);
    let responses = exchange(&[load("app.ts", &app), call("later", json!([]))]);
    let (kind, message) = error_of(&responses[1]);
    assert_eq!(kind, "run");
    assert!(message.contains("returned a Promise"), "{message}");
}

#[test]
fn calling_an_export_the_app_does_not_have_names_it() {
    let app = files(&[("app.ts", "export const value = 1;\n")]);
    let responses = exchange(&[
        load("app.ts", &app),
        call("value", json!([])),
        call("missing", json!([])),
    ]);
    assert_eq!(error_of(&responses[1]).0, "run");
    assert_eq!(
        error_of(&responses[2]),
        ("run", "the App has no function export named missing")
    );
}

#[test]
fn a_tsx_module_may_declare_its_own_h_or_fragment_and_still_render_jsx() {
    let app = files(&[(
        "view.tsx",
        "import { Text } from \"liquid:app\";\nexport function h(): string {\n  return \"mine\";\n}\nexport function Fragment(): string {\n  return \"frag\";\n}\nexport function view() {\n  return <Text>{h()}</Text>;\n}\nexport function names(): string[] {\n  return [h(), Fragment()];\n}\n",
    )]);
    let responses = exchange(&[load("view.tsx", &app), call("names", json!([]))]);
    assert_eq!(responses[0]["status"], "loaded", "{}", responses[0]);
    assert_eq!(
        responses[1],
        json!({"status": "value", "value": ["mine", "frag"]})
    );
}

#[test]
fn a_thrown_error_names_its_own_file_when_another_module_name_ends_the_same_way() {
    let app = files(&[
        (
            "app.ts",
            "import { boom } from \"./myapp\";\nexport function run(): never {\n  return boom();\n}\n",
        ),
        (
            "myapp.ts",
            "export function boom(): never {\n  throw new Error(\"bad\");\n}\n",
        ),
    ]);
    let responses = exchange(&[load("app.ts", &app), call("run", json!([]))]);
    let (kind, message) = error_of(&responses[1]);
    assert_eq!(kind, "run");
    assert!(message.starts_with("myapp.ts:2:"), "{message}");
}
