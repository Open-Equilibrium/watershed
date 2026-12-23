use crate::{
    CPU_TIME_LIMIT_MS, MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL, MAX_WORKER_RESPONSE_BYTES,
    MAX_WRITE_BYTES_PER_CALL, MAX_WRITES_PER_CALL, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES,
    protocol::read_frame,
};
use serde_json::{Value, json};

mod fields;
mod files;
mod live;
mod locales;
mod names;
mod review;
mod window;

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

const OWN_H: &str = r#"export function h(): string { return "mine"; }
export function Fragment(): string { return "frag"; }
export function names() { return [h(), Fragment(), <p>{h()}</p>]; }
"#;

const UI: &str = r#"import { useState, useQuery, useAction } from "liquid:app";
export default function Counter() {
  const [count, setCount] = useState(0);
  const open = useQuery("open");
  const [said, setSaid] = useState("");
  const [first, second] = [useAction("first"), useAction("second")];
  const act = async () => { try { await first(); } catch (error) {} try { await second(); } catch (error) { setSaid(` (${error.message})`); } };
  return <main>
    <p>{`Count ${count} of ${open ?? "?"}${said}`}</p>
    <button onClick={() => setCount(count + 1)}>Add</button>
    <button onClick={act}>Act</button>
    {count > 1 && <marquee />}
  </main>;
}
"#;

fn exchange(requests: &[Value]) -> Vec<String> {
    exchange_values(requests).into_iter().map(text).collect()
}

fn exchange_values(requests: &[Value]) -> Vec<Value> {
    let mut input = Vec::new();
    for request in requests.iter().map(Value::to_string) {
        input.extend((request.len() as u32).to_be_bytes());
        input.extend(request.into_bytes());
    }
    let (mut output, written) = std::io::pipe().expect("a pipe");
    let reading = std::thread::spawn(move || {
        let frames = std::iter::from_fn(|| read_frame(&mut output, usize::MAX).expect("a frame"));
        frames
            .map(|payload| serde_json::from_slice(&payload).expect("JSON"))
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
        "value" if value["type"] == "html" => {
            field(&value["children"][0]["children"][0]["children"][0])
        }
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
    let own = json!(["mine", "frag", {"type": "p", "props": {}, "children": ["mine"]}]);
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
        render("dispatch", json!([2, null])),
        refuse("first"),
        refuse("second"),
        render("push", json!([1, 7])),
        render("fail", json!([1, "the query broke"])),
        render("push", json!([1, 8])),
        render("dispatch", json!([1, null])),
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
run: ui.tsx:12:
null
worker: the App view is not open
worker: malformed request";
    assert_eq!(seen.len(), expected.lines().count(), "{seen:?}");
    for (seen, expected) in seen.iter().zip(expected.lines()) {
        assert!(seen.starts_with(expected), "{seen} is not {expected}");
    }
    assert!(seen[8].ends_with("Error: the query broke"), "{seen:?}");
}

const BARE: &str = "import { app } from \"liquid:app\";\nexport default app({});";

const FREE: &str = r##"import { useState, useInterval } from "liquid:app";
import "./look.css";
import photo from "./dot.svg";
export default function Free() {
  const [name, setName] = useState("Ada");
  useInterval(() => {}, 500);
  return <main className="page">
    <button onClick={() => {}}>Idle</button>
    <input aria-label="Name" value={name} onChange={(event) => setName(event.target.value)} />
    <canvas width={20} height={10} animate draw={(c, { time, width }) => { c.fillStyle = "#f00"; c.fillRect(time, 0, width, 2.123456); }} />
    <img src={photo} alt="A dot" />
  </main>;
}
"##;

const LOOK: &str = ".page { color: red } .page button:hover { color: blue } @media (max-width: 300px) { .page { color: lime } }";
const DOT: &str = "<svg viewBox=\"0 0 4 4\"><circle cx=\"2\" cy=\"2\" r=\"2\"/></svg>";

#[test]
fn free_markup_is_styled_restyled_without_app_code_and_drawn_frame_by_frame() {
    let event = |handler: u64, value: Value| json!({"op": "render", "view": 1, "method": "dispatch", "args": [handler, value]});
    let style = |around: Value, version: u64| {
        event(
            0,
            json!({"op": "style", "turn": 7, "version": version, "around": around}),
        )
    };
    let frame = json!({"op": "frame", "canvas": 0, "frame": {"time": 3, "dt": 0, "width": 20, "height": 10}});
    let seen = exchange_values(&[
        load(
            "app.ts",
            &[
                ("app.ts", BARE),
                ("ui.tsx", FREE),
                ("look.css", LOOK),
                ("dot.svg", DOT),
            ],
        ),
        json!({"op": "open_view", "view": 1}),
        style(json!({"hover": [0, 1, 2]}), 1),
        style(json!({"width": 200}), 1),
        event(0, frame),
        event(3, json!({"value": "Grace"})),
        event(1, Value::Null),
    ]);
    let seen: Vec<Value> = seen
        .into_iter()
        .map(|answer| answer.get("value").cloned().unwrap_or(answer))
        .collect();
    let colour = |answer: &Value, node: &Value| {
        answer["css"]["styles"][node["s"].as_u64().unwrap() as usize]["color"].clone()
    };
    let page = |answer: &Value| answer["children"][0].clone();
    let button = |answer: &Value| page(answer)["children"][0].clone();
    assert_eq!(colour(&seen[1], &page(&seen[1])), "#ff0000ff");
    assert_eq!(
        (&button(&seen[1])["d"], &seen[1]["css"]["timers"][0][1]),
        (&json!(11), &json!(500))
    );
    assert_eq!(
        page(&seen[1])["children"][3]["children"][0]["children"][0]["type"],
        "circle"
    );
    assert_eq!(colour(&seen[2], &button(&seen[2])), "#0000ffff");
    assert_eq!(colour(&seen[3], &page(&seen[3])), "#00ff00ff");
    assert_eq!(
        seen[4]["draw"],
        json!([1, 0xffff_0000_u32, 25, 3, 0, 20, 2.12])
    );
    assert_eq!(
        (
            &page(&seen[5])["children"][1]["props"]["value"],
            &seen[5]["css"]["version"],
            &seen[5]["css"]["turn"]
        ),
        (&json!("Grace"), &json!(2), &json!(7))
    );
    assert_eq!(seen[6]["type"], "same");
}

#[test]
fn numbers_an_app_reckoned_are_sent_short_and_its_texts_whole() {
    let source = "const third = 100 / 3;\nexport default () => <main style={{ width: `${third}%`, fontFamily: '\"A 1.23456789\"' }}><svg><path d={`M${third} 0L1 1`} /></svg><p>{third}</p></main>;\nimport \"./look.css\";";
    let files = [("app.ts", BARE), ("ui.tsx", source), ("look.css", LOOK)];
    let all = Value::from(exchange_values(&[
        load("app.ts", &files),
        json!({"op": "open_view", "view": 1}),
    ]))
    .to_string();
    for part in ["M33.333333 0L1 1", "33.333333333333336", "A 1.23456789"] {
        assert!(all.contains(part), "{part}\n{all}");
    }
    assert!(!all.contains("33.333333333333336%"), "{all}");
}

#[test]
fn free_markup_that_cannot_work_fails_at_its_line() {
    let forgot = "export default () => <main />;";
    for (source, line, part) in [
        (
            "export default () => <main>\n  <a href=\"./x.pdf\" download>x</a></main>;",
            ":2:",
            "saves no files",
        ),
        (
            "export default () => <main>\n  <p class=\"x\">x</p></main>;",
            ":2:",
            "className",
        ),
        (
            "export default () => <main>\n  <p style={{ offsetPath: \"circle(9px)\" }}>x</p></main>;",
            ":2:",
            "@keyframes",
        ),
        (
            "export default () => <main><img src=\"https://example.com/x.png\" /></main>;",
            "",
            "no internet",
        ),
        (
            "export default () => <main>\n  <div contentEditable><b>x</b></div></main>;",
            ":2:",
            "holds only text",
        ),
        (
            "export default () => <main>\n  <input contentEditable /></main>;",
            ":2:",
            "takes no contentEditable",
        ),
        (
            "export default () => <main />;\nimport look from \"./look.css\";",
            ":2:",
            "exports nothing",
        ),
        (forgot, "look.css", "no file imports it"),
    ] {
        let bare = source.contains("look.css") || source == forgot;
        let source = if bare {
            source.to_owned()
        } else {
            format!("{source}\nimport \"./look.css\";")
        };
        let files = [
            ("app.ts", BARE),
            ("ui.tsx", source.as_str()),
            ("look.css", LOOK),
        ];
        let all = exchange(&[
            load("app.ts", &files),
            json!({"op": "open_view", "view": 1}),
        ])
        .join("\n");
        assert!(all.contains(part) && all.contains(line), "{source}\n{all}");
    }
}

#[test]
fn a_picture_reaches_the_worker_by_name_and_size_and_never_as_text() {
    let ui = "import logo from \"./logo.png\";
export default () => <main><img src={logo} /><img src=\"./gone.png\" /></main>;";
    let open = json!({"op": "open_view", "view": 1});
    let shown = |ui: &str, assets: Value| {
        let mut app = load("app.ts", &[("app.ts", BARE), ("ui.tsx", ui)]);
        app["assets"] = assets;
        exchange_values(&[app, open.clone()])
    };
    let logo = json!({"logo.png": {"picture": {"width": 4, "height": 3}}});
    let seen = shown(&ui.replace("./gone.png", "logo.png"), logo.clone());
    let images = &seen[1]["value"]["children"][0]["children"];
    assert_eq!(images[0]["props"]["src"], "logo.png", "{seen:?}");
    assert_eq!(images[1]["props"]["src"], "logo.png");
    assert!(text(shown(ui, logo)[1].clone()).contains("no image file ./gone.png"));
    let outside = json!({"../logo.png": {"picture": {"width": 4, "height": 3}}});
    assert!(text(shown(ui, outside)[0].clone()).contains("relative paths"));
    let mut told = load("app.ts", &[("app.ts", BARE), ("logo.png", "iVBORw0KGgo=")]);
    told["assets"] = json!({});
    let refused = exchange(&[told]).remove(0);
    assert!(
        refused.contains("logo.png: a picture or font is a file, not text"),
        "{refused}"
    );
}

#[test]
fn a_view_with_drawings_and_a_canvas_stays_within_its_bounds() {
    let show = |ui: &str, frame: bool| {
        let source = format!("import many from \"./many.svg\";\n{ui}");
        let many = format!("<svg>{}</svg>", "<g/>".repeat(1_500));
        let files = [
            ("app.ts", BARE),
            ("ui.tsx", source.as_str()),
            ("many.svg", many.as_str()),
        ];
        let frame_event = json!({"op": "frame", "canvas": 0, "frame": {"time": 0, "dt": 0, "width": 9, "height": 9}});
        let mut requests = vec![
            load("app.ts", &files),
            json!({"op": "open_view", "view": 1}),
        ];
        if frame {
            requests.push(
                json!({"op": "render", "view": 1, "method": "dispatch", "args": [0, frame_event]}),
            );
        }
        exchange(&requests).pop().expect("an answer")
    };
    let canvas =
        |draw: &str| format!("export default () => <canvas draw={{(c) => {{ {draw} }}}} />;");
    for (ui, frame, part) in [
        (
            "export default () => <p><img src={many}/><img src={many}/></p>;".into(),
            false,
            "SVG files",
        ),
        (
            canvas("for (let i = 0; i <= 20000; i++) c.beginPath();"),
            true,
            "20000 commands",
        ),
        (
            canvas("c.setLineDash(Array(1001).fill(1));"),
            true,
            "1000 lengths",
        ),
        (canvas("c.createImageData(2, 0);"), true, "above 0"),
        (canvas("c.createImageData(2048, 1024);"), true, "1,048,576"),
        (canvas("c.putImageData({}, 0, 0);"), true, "createImageData"),
        (
            canvas("c.putImageData(new ImageData(2, 2), 0, 0, 0, 0, 1, 1);"),
            true,
            "smaller image",
        ),
        (
            canvas(
                "const i = c.createImageData(1024, 1024); c.putImageData(i, 0, 0); c.putImageData(i, 1, 0);",
            ),
            true,
            "1048576 pixels",
        ),
        (
            canvas(
                "const i = c.createImageData(512, 512); let n = 1; for (let k = 0; k < i.data.length; k++) i.data[k] = (n = n * 48271 % 2147483647) >> 8 & 255; c.putImageData(i, 0, 0);",
            ),
            true,
            "packed bytes",
        ),
        (canvas("c.setLineDash([\"x\"]);"), true, "finite number"),
        (canvas("c.font = {};"), true, "is text"),
        (canvas("c.moveTo(NaN, 1);"), true, "finite number"),
        (
            canvas("c.drawImage(\"https://example.com/x.png\", 0, 0, 1, 1);"),
            true,
            "no internet",
        ),
        (
            canvas(
                "const g = c.createLinearGradient(0, 0, 1, 1); for (let i = 0; i < 129; i++) g.addColorStop(0, \"red\"); c.fillStyle = g;",
            ),
            true,
            "128 stops",
        ),
    ] {
        let seen = show(&ui, frame);
        assert!(seen.contains(part), "{part}: {seen}");
    }
    let blurred = show(&canvas("c.shadowBlur = 1e9;"), true);
    assert!(blurred.contains("[10,200.0]"), "{blurred}");
}
