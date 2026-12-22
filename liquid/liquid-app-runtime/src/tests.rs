use crate::{
    CPU_TIME_LIMIT_MS, MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL, MAX_WORKER_RESPONSE_BYTES,
    MAX_WRITE_BYTES_PER_CALL, MAX_WRITES_PER_CALL, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES,
    protocol::read_frame,
};
use serde_json::{Value, json};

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
  actions: {
    fill: action({ description: "Add many" }, (db) => { for (let i = 0; i < 501; i++) db.table(items).insert({ name: "x" }); }),
    stuff: action({ description: "Add big" }, (db) => { for (let i = 0; i < 3; i++) { try { db.table(items).insert({ name: "x".repeat(530000) }); } catch (error) {} } }),
  },
});
"#;

const MATH: &str = "export function add(a: number, b: number): number {\n  return a + b;\n}\n";

const OWN_H: &str = r#"import { Text } from "liquid:app";
export function h(): string { return "mine"; }
export function Fragment(): string { return "frag"; }
export function names() { return [h(), Fragment(), <Text>{h()}</Text>]; }
"#;

const UI: &str = r#"import { Stack, Text, Button, Drawing, Circle, useState, useQuery, useAction } from "liquid:app";
export default function Counter() {
  const [count, setCount] = useState(0);
  const open = useQuery("open");
  const [said, setSaid] = useState("");
  const [first, second] = [useAction("first"), useAction("second")];
  const act = async () => { try { await first(); } catch (error) {} try { await second(); } catch (error) { setSaid(` (${error.message})`); } };
  return <Stack>
    <Text>{`Count ${count} of ${open ?? "?"}${said}`}</Text>
    <Button onPress={() => setCount(count + 1)}>Add</Button>
    <Button onPress={act}>Act</Button>
    <Drawing width={10} height={10}><Circle cx={5} cy={5} r={count * 4} fill="accent" /></Drawing>
  </Stack>;
}
"#;

fn exchange(requests: &[Value]) -> Vec<String> {
    let mut input = Vec::new();
    for request in requests.iter().map(Value::to_string) {
        input.extend((request.len() as u32).to_be_bytes());
        input.extend(request.into_bytes());
    }
    let (mut output, written) = std::io::pipe().expect("a pipe");
    let reading = std::thread::spawn(move || {
        let frames = std::iter::from_fn(|| read_frame(&mut output, usize::MAX).expect("a frame"));
        frames
            .map(|payload| text(serde_json::from_slice(&payload).expect("JSON")))
            .collect()
    });
    let _ = crate::worker::serve(std::io::Cursor::new(input), written);
    reading.join().expect("the reader ends")
}

fn text(response: Value) -> String {
    let field = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let value = &response["value"];
    match field(&response["status"]).as_str() {
        "error" => format!(
            "{}: {}",
            field(&response["kind"]),
            field(&response["message"])
        ),
        "ask" => format!("ask {}", field(&response["request"]["op"])),
        "value" if value["type"] == "Stack" => field(&value["children"][0]["children"][0]),
        "value" => value.to_string(),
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
    let cases = format!(
        r#"count => 1
count => 1
probe => "undefined,undefined,undefined,undefined,undefined,undefined"
total => 9
boom => run: app.ts:9:13: Error: boom
later => run: later returned a Promise; App exports return JSON values
value => run: the App has no function export named value
spin => limit: App exceeded its CPU time limit of {CPU_TIME_LIMIT_MS} ms
bomb => limit: App exceeded its memory limit of {MEMORY_LIMIT_BYTES} bytes
down => limit: App exceeded its stack limit of {STACK_LIMIT_BYTES} bytes
big => limit: a message exceeds the limit of {MAX_WORKER_RESPONSE_BYTES} bytes"#
    );
    let (mut requests, mut expected) = (vec![app.clone()], vec!["loaded".to_owned()]);
    for (export, outcome) in cases.lines().filter_map(|case| case.split_once(" => ")) {
        requests.push(call(export));
        expected.push(outcome.to_owned());
        if outcome.starts_with("limit") {
            requests.push(app.clone());
            expected.push("loaded".to_owned());
        }
    }
    let copy = "export function boom(): number {\n  throw new Error(\"copy\");\n}\n";
    requests.extend([load("own.tsx", &[("own.tsx", OWN_H)]), call("names")]);
    requests.extend([
        load("form (copy).ts", &[("form (copy).ts", copy)]),
        call("boom"),
    ]);
    let own = json!(["mine", "frag", {"type": "Text", "props": {}, "children": ["mine"]}]);
    let copied = "run: form (copy).ts:2:13: Error: copy".to_owned();
    expected.extend([
        "loaded".to_owned(),
        own.to_string(),
        "loaded".to_owned(),
        copied,
    ]);
    assert_eq!(exchange(&requests), expected);
}

#[test]
fn host_refusals_and_per_call_limits_fail_the_call_even_when_the_app_catches_them() {
    let refusal = json!({"op": "refuse", "kind": "run", "message": "not connected to Tasks"});
    let rows = answer(json!({"rows": vec![json!({"id": "r"}); 3_000]}));
    let bytes = answer(json!({"rows": ["x".repeat(2_100_000)]}));
    let (app, row) = (
        load("app.ts", &[("app.ts", APP), ("math.ts", MATH)]),
        answer(json!({"id": "r"})),
    );
    let mut requests = vec![
        app.clone(),
        call("queries.guarded"),
        refusal,
        call("actions.fill"),
    ];
    requests.extend(vec![row.clone(); MAX_WRITES_PER_CALL]);
    requests.extend([app.clone(), call("queries.spree"), rows.clone(), rows]);
    requests.extend([app.clone(), call("queries.spree"), bytes.clone(), bytes]);
    requests.extend([app, call("actions.stuff"), row, answer(json!(1))]);
    let mut runs: Vec<(String, usize)> = Vec::new();
    for seen in exchange(&requests) {
        match runs.last_mut() {
            Some((last, count)) if *last == seen => *count += 1,
            _ => runs.push((seen, 1)),
        }
    }
    let runs: Vec<String> = runs
        .iter()
        .map(|(seen, count)| format!("{count} {seen}"))
        .collect();
    let expected = format!(
        "1 loaded
1 ask list
1 run: not connected to Tasks
{MAX_WRITES_PER_CALL} ask insert
1 limit: App writes more than {MAX_WRITES_PER_CALL} rows in one call
1 loaded
2 ask list
1 limit: App reads more than {MAX_READ_ROWS_PER_CALL} rows in one call
1 loaded
2 ask list
1 limit: App reads more than {MAX_READ_BYTES_PER_CALL} bytes in one call
1 loaded
1 ask insert
1 limit: App writes more than {MAX_WRITE_BYTES_PER_CALL} bytes in one call
1 worker: the host answered outside an App call"
    );
    assert_eq!(runs.join("\n"), expected);
}

#[test]
fn a_view_keeps_its_state_across_events_and_pushed_results_and_ends_with_its_close() {
    let render = |method: &str, args: Value| json!({"op": "render", "view": 1, "method": method, "args": args});
    let refuse = |message: &str| json!({"op": "refuse", "kind": "run", "message": message});
    let seen = exchange(&[
        load(
            "app.ts",
            &[("app.ts", "export const a = 1;"), ("ui.tsx", UI)],
        ),
        json!({"op": "open_view", "view": 1}),
        answer(json!({"pending": true})),
        render("dispatch", json!([1, null])),
        render("dispatch", json!([4, null])),
        refuse("first"),
        refuse("second"),
        render("push", json!([1, 7])),
        render("fail", json!([1, "the query broke"])),
        render("push", json!([1, 8])),
        render("dispatch", json!([9, null])),
        json!({"op": "close_view", "view": 1}),
        render("push", json!([1, 7])),
        json!("not a request"),
    ]);
    let expected = "loaded
ask watch
Count 0 of ?
Count 1 of ?
ask action
ask action
Count 1 of ? (second)
Count 1 of 7 (second)
run: ui.tsx:4:
Count 1 of 8 (second)
run: Circle: cx - r must lie inside the Drawing
null
worker: the App view is not open
worker: malformed request";
    assert_eq!(seen.len(), expected.lines().count(), "{seen:?}");
    for (seen, expected) in seen.iter().zip(expected.lines()) {
        assert!(seen.starts_with(expected), "{seen} is not {expected}");
    }
    assert!(seen[8].ends_with("Error: the query broke"), "{seen:?}");
}

#[test]
fn an_app_cannot_ask_to_install_or_sign_in_a_provider() {
    for op in [
        "install_provider",
        "start_sign_in",
        "sign_out",
        "change_provider",
    ] {
        let request = json!({"op": op, "instance": "codex", "name": "codex"});
        assert!(crate::ViewRequest::parse(&request).is_err(), "{op}");
    }
}
