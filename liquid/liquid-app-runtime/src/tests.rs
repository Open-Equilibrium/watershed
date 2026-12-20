use crate::{
    CPU_TIME_LIMIT_MS, MAX_WORKER_RESPONSE_BYTES, MAX_WRITES_PER_CALL, MEMORY_LIMIT_BYTES,
    STACK_LIMIT_BYTES, protocol::read_frame,
};
use serde_json::{Value, json};
use std::{cell::RefCell, io::Write, rc::Rc};

const APP: &str = r#"import { add } from "./math";
import { app, query, action, table, text } from "liquid:app";
const items = table("Items", { name: text() });
let calls = 0;
export function count(): number { return ++calls; }
export function probe(): string { return [typeof fetch, typeof require, typeof process, typeof std, typeof os, typeof __liquid_host].join(); }
export function total(xs: number[] = [4, 5]): number { return xs.reduce((sum: number, x: number) => add(sum, x), 0); }
export function boom(): number {
  throw new Error("boom");
}
export async function later(): Promise<number> { return 1; }
export const value = 1;
export function spin(): void { while (true) {} }
export function bomb(): number { const parts: string[] = []; while (true) parts.push("x".repeat(1 << 20)); }
export function down(n: number = 0): number { return down(n + 1) + 1; }
export function big(): string { return "x".repeat(1 << 20); }
export default app({
  tables: { items },
  queries: {
    guarded: query((db) => { try { db.table("Tasks").list(); } catch (error) { return "caught"; } return "read"; }),
    spree: query((db) => { for (let i = 0; i < 3; i++) { try { db.table(items).list({ limit: 500 }); } catch (error) {} } return 1; }),
  },
  actions: { fill: action({ description: "Add many" }, (db) => { for (let i = 0; i < 501; i++) db.table(items).insert({ name: "x" }); }) },
});
"#;

const MATH: &str = "export function add(a: number, b: number): number {\n  return a + b;\n}\n";

const OWN_H: &str = r#"import { Text } from "liquid:app";
export function h(): string { return "mine"; }
export function Fragment(): string { return "frag"; }
export function names() { return [h(), Fragment(), <Text>{h()}</Text>]; }
"#;

const UI: &str = r#"import { Stack, Text, Button, Drawing, Circle, useState, useQuery } from "liquid:app";
export default function Counter() {
  const [count, setCount] = useState(0);
  const open = useQuery("open");
  return <Stack>
    <Text>{`Count ${count} of ${open ?? "?"}`}</Text>
    <Button onPress={() => setCount(count + 1)}>Add</Button>
    <Drawing width={10} height={10}><Circle cx={5} cy={5} r={count * 4} fill="accent" /></Drawing>
  </Stack>;
}
"#;

#[derive(Clone, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn exchange(requests: &[Value]) -> Vec<String> {
    let mut input = Vec::new();
    for request in requests {
        let payload = request
            .as_str()
            .map_or_else(|| request.to_string(), str::to_owned);
        input.extend((payload.len() as u32).to_be_bytes());
        input.extend(payload.into_bytes());
    }
    let output = Output::default();
    let _ = crate::worker::serve(std::io::Cursor::new(input), output.clone());
    let bytes = output.0.take();
    let mut reader = &bytes[..];
    let responses = std::iter::from_fn(|| read_frame(&mut reader, usize::MAX).expect("a frame"));
    responses
        .map(|payload| text(&serde_json::from_slice(&payload).expect("a JSON response")))
        .collect()
}

fn text(response: &Value) -> String {
    match response["status"].as_str().unwrap_or_default() {
        "error" => format!(
            "{}: {}",
            response["kind"].as_str().unwrap_or_default(),
            response["message"].as_str().unwrap_or_default()
        ),
        "value" => response["value"].to_string(),
        "ask" => format!(
            "ask {}",
            response["request"]["op"].as_str().unwrap_or_default()
        ),
        status => status.to_owned(),
    }
}

fn load(entry: &str, files: &[(&str, &str)]) -> Value {
    let files: serde_json::Map<String, Value> = files
        .iter()
        .map(|(name, source)| (name.to_string(), json!(source)))
        .collect();
    json!({"op": "load", "entry": entry, "files": files})
}

fn call(export: &str) -> Value {
    json!({"op": "call", "export": export, "args": []})
}

fn answer(value: Value) -> Value {
    json!({"op": "answer", "value": value})
}

#[test]
fn app_files_that_leave_the_app_or_do_not_build_fail_at_their_file_and_line() {
    for case in [
        "app.ts:1:|export const a: = 1;",
        "view.tsx:2:|import { h } from \"liquid:app\";\nexport const v = <p>hi</p;",
        "app.ts:2:|export const a = 1;\nimport x from \"lodash\";",
        "app.ts:1:|import fs from \"node:fs\";\nimport * as std from \"std\";",
        "app.ts:2:|\nimport y from \"/etc/hosts\";",
        "app.ts:2:|export const a = 1;\nimport z from \"./missing\";",
        "app.ts:1:|import s from \"../secret\";",
        "app.ts:1:|export const load = () => import(\"./lib\");",
        "app.ts:1:|import { nope } from \"liquid:app\";",
        "app.ts:2:|export const a = 1;\nimport def from \"liquid:app\";",
        "notes.md: Apps hold|text",
    ] {
        let (prefix, source) = case.split_once('|').unwrap();
        let name = &prefix[..prefix.find(':').unwrap()];
        let seen = exchange(&[load(name, &[(name, source)])]);
        assert!(seen[0].starts_with(&format!("build: {prefix}")), "{seen:?}");
    }
    let seen = exchange(&[load("main.ts", &[("app.ts", "")])]);
    assert_eq!(seen, ["build: the App has no entry file main.ts"]);
}

#[test]
fn each_call_runs_in_a_fresh_context_without_host_apis_and_names_its_error_or_limit() {
    let app = load("app.ts", &[("app.ts", APP), ("math.ts", MATH)]);
    let mut requests = vec![app.clone()];
    requests.extend(["count", "count", "probe", "total", "boom", "later", "value"].map(call));
    for export in ["spin", "bomb", "down", "big"] {
        requests.extend([call(export), app.clone()]);
    }
    requests.extend([load("own.tsx", &[("own.tsx", OWN_H)]), call("names")]);
    let undefined = json!(["undefined"; 6].join(",")).to_string();
    let own =
        json!(["mine", "frag", {"type": "Text", "props": {}, "children": ["mine"]}]).to_string();
    let expected: [&str; 18] = [
        "loaded",
        "1",
        "1",
        &undefined,
        "9",
        "run: app.ts:9:13: Error: boom",
        "run: later returned a Promise; App exports return JSON values",
        "run: the App has no function export named value",
        &format!("limit: App exceeded its CPU time limit of {CPU_TIME_LIMIT_MS} ms"),
        "loaded",
        &format!("limit: App exceeded its memory limit of {MEMORY_LIMIT_BYTES} bytes"),
        "loaded",
        &format!("limit: App exceeded its stack limit of {STACK_LIMIT_BYTES} bytes"),
        "loaded",
        &format!("limit: a message exceeds the limit of {MAX_WORKER_RESPONSE_BYTES} bytes"),
        "loaded",
        "loaded",
        &own,
    ];
    assert_eq!(exchange(&requests), expected);
}

#[test]
fn host_refusals_and_per_call_limits_fail_the_call_even_when_the_app_catches_them() {
    let refusal = json!({"op": "refuse", "kind": "run", "message": "not connected to Tasks"});
    let rows = answer(json!({"rows": vec![json!({"id": "r"}); 3_000]}));
    let app = load("app.ts", &[("app.ts", APP), ("math.ts", MATH)]);
    let mut requests = vec![
        app.clone(),
        call("queries.guarded"),
        refusal,
        call("actions.fill"),
    ];
    requests.extend(vec![answer(json!({"id": "r"})); MAX_WRITES_PER_CALL]);
    requests.extend([
        app,
        call("queries.spree"),
        rows.clone(),
        rows,
        answer(json!(1)),
    ]);
    let (asks, other): (Vec<String>, Vec<String>) = exchange(&requests)
        .into_iter()
        .partition(|seen| seen.starts_with("ask"));
    let limited = "reads and writes past a limit never reach the host";
    assert_eq!(asks.len(), 1 + MAX_WRITES_PER_CALL + 2, "{limited}");
    let writes = format!("limit: App writes more than {MAX_WRITES_PER_CALL} rows in one call");
    let reads = "limit: App reads more than 5000 rows in one call";
    let outside = "worker: the host answered outside an App call";
    let expected: [&str; 6] = [
        "loaded",
        "run: not connected to Tasks",
        &writes,
        "loaded",
        reads,
        outside,
    ];
    assert_eq!(other, expected);
}

#[test]
fn a_view_keeps_its_state_across_events_and_pushed_results_and_ends_with_its_close() {
    let tree = |count: u64, open: &str, handler: u64| {
        let label =
            json!({"type": "Text", "props": {}, "children": [format!("Count {count} of {open}")]});
        let button = json!({"type": "Button", "props": {"onPress": {"handler": handler}}, "children": ["Add"]});
        let circle = json!({"type": "Circle", "props": {"cx": 5, "cy": 5, "r": count * 4, "fill": "accent"}, "children": []});
        let drawing =
            json!({"type": "Drawing", "props": {"width": 10, "height": 10}, "children": [circle]});
        json!({"type": "Stack", "props": {}, "children": [label, button, drawing]}).to_string()
    };
    let render = |method: &str, args: Value| json!({"op": "render", "view": 1, "method": method, "args": args});
    let seen = exchange(&[
        load(
            "app.ts",
            &[("app.ts", "export const a = 1;"), ("ui.tsx", UI)],
        ),
        json!({"op": "open_view", "view": 1}),
        answer(json!({"pending": true})),
        render("dispatch", json!([1, null])),
        render("push", json!([1, 7])),
        render("fail", json!([1, "the query broke"])),
        render("push", json!([1, 8])),
        render("dispatch", json!([4, null])),
        json!({"op": "close_view", "view": 1}),
        render("push", json!([1, 7])),
        json!("{not json"),
    ]);
    assert_eq!(
        seen[..5],
        [
            "loaded".into(),
            "ask watch".into(),
            tree(0, "?", 1),
            tree(1, "?", 2),
            tree(1, "7", 3)
        ]
    );
    assert!(
        seen[5].starts_with("run: ui.tsx:4:") && seen[5].ends_with("Error: the query broke"),
        "{seen:?}"
    );
    assert_eq!(seen[6], tree(1, "8", 4));
    let tail = [
        "run: Circle: cx - r must lie inside the Drawing",
        "null",
        "worker: the App view is not open",
    ];
    assert_eq!(seen[7..10], tail);
    assert!(
        seen[10].starts_with("worker: malformed request"),
        "{seen:?}"
    );
}
