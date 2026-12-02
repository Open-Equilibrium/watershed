mod common;

use common::{files, spawn};
use liquid_app_runtime::{AppError, AppErrorKind, Host, MAX_VIEW_NODES, NoHost};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const APP: &str = "import { app } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: {}, actions: {} });\n";

const COUNTER: &str = "import { Stack, Text, Button, useState } from \"liquid:app\";\n\nexport default function Counter() {\n  const [count, setCount] = useState(0);\n  return (\n    <Stack>\n      <Text>{`Count ${count}`}</Text>\n      <Button onPress={() => setCount(count + 1)}>Add</Button>\n    </Stack>\n  );\n}\n";

const TODOS: &str = "import { Stack, Text, Button, TextField, useAction, useQuery, useState } from \"liquid:app\";\n\nexport default function Todos() {\n  const rows = useQuery(\"open\", {});\n  const addTask = useAction(\"addTask\");\n  const [title, setTitle] = useState(\"\");\n  const [error, setError] = useState(\"\");\n  return (\n    <Stack>\n      {rows === undefined ? <Text>Loading</Text> : rows.map((row) => <Text>{row}</Text>)}\n      <TextField value={title} onChange={setTitle} />\n      <Button onPress={async () => {\n        try {\n          await addTask({ title });\n          setTitle(\"\");\n        } catch (failure) {\n          setError(failure.message);\n        }\n      }}>Add</Button>\n      {error ? <Text>{error}</Text> : null}\n    </Stack>\n  );\n}\n";

fn app_with(ui: &str) -> BTreeMap<String, String> {
    files(&[("app.ts", APP), ("ui.tsx", ui)])
}

fn handler_of(tree: &Value, kind: &str, prop: &str) -> u64 {
    find_node(tree, kind)
        .and_then(|node| node["props"][prop]["handler"].as_u64())
        .unwrap_or_else(|| panic!("no {kind} with a {prop} handler in {tree}"))
}

fn find_node<'a>(tree: &'a Value, kind: &str) -> Option<&'a Value> {
    if tree["type"] == kind {
        return Some(tree);
    }
    match tree {
        Value::Array(items) => items.iter().find_map(|item| find_node(item, kind)),
        Value::Object(_) => tree["children"]
            .as_array()?
            .iter()
            .find_map(|child| find_node(child, kind)),
        _ => None,
    }
}

struct Todos {
    rows: Option<Value>,
    action: Result<Value, String>,
    seen: Vec<Value>,
}

impl Host for Todos {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        self.seen.push(request.clone());
        match request["op"].as_str() {
            Some("watch") => Ok(match &self.rows {
                Some(rows) => json!({"value": rows}),
                None => json!({"pending": true}),
            }),
            Some("action") => self
                .action
                .clone()
                .map_err(|message| AppError::new(AppErrorKind::Run, message)),
            _ => Err(AppError::new(AppErrorKind::Run, "refused")),
        }
    }
}

#[test]
fn an_event_rerenders_the_view_with_its_state() {
    let mut worker = spawn();
    worker
        .load("app.ts", app_with(COUNTER))
        .expect("the App loads");
    let tree = worker.open_view(1, &mut NoHost).expect("the view opens");
    assert!(tree.to_string().contains("Count 0"), "{tree}");
    let handler = handler_of(&tree, "Button", "onPress");
    let tree = worker
        .view_event(1, handler, Value::Null, &mut NoHost)
        .expect("the event renders");
    assert!(tree.to_string().contains("Count 1"), "{tree}");
}

#[test]
fn two_views_of_one_app_keep_their_own_state() {
    let mut worker = spawn();
    worker
        .load("app.ts", app_with(COUNTER))
        .expect("the App loads");
    let first = worker
        .open_view(1, &mut NoHost)
        .expect("the first view opens");
    let second_open = worker
        .open_view(2, &mut NoHost)
        .expect("the second view opens");
    let first_after = worker
        .view_event(
            1,
            handler_of(&first, "Button", "onPress"),
            Value::Null,
            &mut NoHost,
        )
        .expect("the first view's event renders");
    assert!(first_after.to_string().contains("Count 1"), "{first_after}");
    let second = worker
        .view_event(
            2,
            handler_of(&second_open, "Button", "onPress"),
            Value::Null,
            &mut NoHost,
        )
        .expect("the second view's event renders");
    assert!(
        second.to_string().contains("Count 1"),
        "the second view counts its own events, not the first's: {second}"
    );
    let again = worker
        .view_event(
            1,
            handler_of(&first_after, "Button", "onPress"),
            Value::Null,
            &mut NoHost,
        )
        .expect("the first view renders again");
    assert!(again.to_string().contains("Count 2"), "{again}");
}

#[test]
fn closing_a_view_releases_its_session() {
    let mut worker = spawn();
    worker
        .load("app.ts", app_with(COUNTER))
        .expect("the App loads");
    let tree = worker.open_view(1, &mut NoHost).expect("the view opens");
    worker.close_view(1);
    let error = worker
        .view_event(
            1,
            handler_of(&tree, "Button", "onPress"),
            Value::Null,
            &mut NoHost,
        )
        .expect_err("a closed view takes no events");
    assert_eq!(error.kind(), AppErrorKind::Worker);
    assert!(error.message().contains("not open"), "{error}");
}

#[test]
fn a_todo_view_reads_its_rows_runs_an_action_and_shows_its_error() {
    let mut host = Todos {
        rows: None,
        action: Ok(json!("added")),
        seen: Vec::new(),
    };
    let mut worker = spawn();
    worker
        .load("app.ts", app_with(TODOS))
        .expect("the App loads");
    let tree = worker.open_view(1, &mut host).expect("the view opens");
    assert!(tree.to_string().contains("Loading"), "{tree}");
    assert_eq!(
        host.seen.last(),
        Some(&json!({"op": "watch", "slot": 0, "name": "open", "args": {}})),
        "the first render subscribes to the query"
    );

    let rows = worker
        .view_push(1, 0, json!(["Run"]), &mut host)
        .expect("the pushed rows render");
    assert!(rows.to_string().contains("Run"), "{rows}");

    let typed = worker
        .view_event(
            1,
            handler_of(&rows, "TextField", "onChange"),
            json!("Walk"),
            &mut host,
        )
        .expect("typing renders");
    let added = worker
        .view_event(
            1,
            handler_of(&typed, "Button", "onPress"),
            Value::Null,
            &mut host,
        )
        .expect("the press renders");
    assert_eq!(
        host.seen.last(),
        Some(&json!({"op": "action", "name": "addTask", "args": {"title": "Walk"}})),
    );
    assert!(!added.to_string().contains("Loading"), "{added}");

    let rows = worker
        .view_push(1, 0, json!(["Run", "Walk"]), &mut host)
        .expect("the live query's next result renders");
    assert!(rows.to_string().contains("Walk"), "{rows}");

    host.action = Err("the caller's Role does not allow running addTask".into());
    let refused = worker
        .view_event(
            1,
            handler_of(&rows, "Button", "onPress"),
            Value::Null,
            &mut host,
        )
        .expect("a refused action renders its error");
    assert!(
        refused
            .to_string()
            .contains("the caller's Role does not allow running addTask"),
        "{refused}"
    );
}

#[test]
fn closing_the_last_view_stops_the_worker_process() {
    let mut worker = spawn();
    worker
        .load("app.ts", app_with(COUNTER))
        .expect("the App loads");
    worker.open_view(1, &mut NoHost).expect("the view opens");
    worker
        .open_view(2, &mut NoHost)
        .expect("a second view opens");
    worker.close_view(1);
    assert!(worker.pid().is_some(), "a view is still open");
    worker.close_view(2);
    assert_eq!(worker.pid(), None, "no view keeps the worker running");
}

#[test]
fn a_view_over_the_node_cap_leaves_the_other_view_of_the_app_answering() {
    let ui = r#"import { Stack, Text, Button, TextField, useState } from "liquid:app";

export default function Views() {
  const [count, setCount] = useState(0);
  const [text, setText] = useState("");
  return (
    <Stack>
      <Text>{`Count ${count}`}</Text>
      <TextField value={text} onChange={setText} />
      <Button onPress={() => setCount(count + 1)}>Add</Button>
      {text === "grow" ? Array.from({ length: 2001 }, (_, i) => <Text>{String(i)}</Text>) : null}
    </Stack>
  );
}
"#;
    let mut worker = spawn();
    worker.load("app.ts", app_with(ui)).expect("the App loads");
    let grow = worker
        .open_view(1, &mut NoHost)
        .expect("the first view opens");
    let other = worker
        .open_view(2, &mut NoHost)
        .expect("the second view opens");
    let error = worker
        .view_event(
            1,
            handler_of(&grow, "TextField", "onChange"),
            json!("grow"),
            &mut NoHost,
        )
        .expect_err("the first view is over the node cap");
    assert_eq!(error.kind(), AppErrorKind::Limit);
    assert!(
        error.message().contains(&MAX_VIEW_NODES.to_string()),
        "{error}"
    );
    let tree = worker
        .view_event(
            2,
            handler_of(&other, "Button", "onPress"),
            Value::Null,
            &mut NoHost,
        )
        .expect("the second view still answers");
    assert!(tree.to_string().contains("Count 1"), "{tree}");
}

#[test]
fn an_html_tag_fails_the_render_and_names_its_file_and_line() {
    let ui = "import { Text } from \"liquid:app\";\n\nexport default function View() {\n  return <div>x</div>;\n}\n";
    let mut worker = spawn();
    worker.load("app.ts", app_with(ui)).expect("the App loads");
    let error = worker
        .open_view(1, &mut NoHost)
        .expect_err("an HTML tag is refused");
    assert!(error.message().contains("unknown element div"), "{error}");
    assert!(error.message().starts_with("ui.tsx:4:"), "{error}");
}

#[test]
fn a_style_or_class_prop_fails_the_render() {
    let ui = "import { Text } from \"liquid:app\";\n\nexport default function View() {\n  return <Text className=\"big\">x</Text>;\n}\n";
    let mut worker = spawn();
    worker.load("app.ts", app_with(ui)).expect("the App loads");
    let error = worker
        .open_view(1, &mut NoHost)
        .expect_err("a className prop is refused");
    assert!(error.message().contains("className"), "{error}");
}

#[test]
fn a_view_over_the_node_cap_is_refused_and_the_cap_is_named() {
    let ui = "import { Stack, Text } from \"liquid:app\";\n\nexport default function View() {\n  return <Stack>{Array.from({ length: 2001 }, (_, i) => <Text>{String(i)}</Text>)}</Stack>;\n}\n";
    let mut worker = spawn();
    worker.load("app.ts", app_with(ui)).expect("the App loads");
    let error = worker
        .open_view(1, &mut NoHost)
        .expect_err("the tree is over the cap");
    assert_eq!(error.kind(), AppErrorKind::Limit);
    assert!(
        error.message().contains(&MAX_VIEW_NODES.to_string()),
        "{error}"
    );
}

fn view_returning(body: &str) -> BTreeMap<String, String> {
    let mut ui = String::from(
        "import { Stack, Text, Drawing, Rect, Circle, Line, Path, Label } from \"liquid:app\";\n\nexport default function View() {\n  return ",
    );
    ui.push_str(body);
    ui.push_str(";\n}\n");
    app_with(&ui)
}

#[test]
fn bad_drawing_props_and_colours_fail_the_render_and_name_the_shape() {
    let cases = [
        (
            "<Drawing width={100} height={50}><Rect x={0} y={0} width={20} /></Drawing>",
            "Rect",
        ),
        (
            "<Drawing width={100} height={50}><Rect x={90} y={0} width={20} height={10} /></Drawing>",
            "Rect",
        ),
        (
            "<Drawing width={100} height={50}><Circle cx={10} cy={10} r={-3} /></Drawing>",
            "Circle",
        ),
        (
            "<Drawing width={100} height={50}><Line x1={NaN} y1={0} x2={10} y2={10} /></Drawing>",
            "Line",
        ),
        (
            "<Drawing width={100} height={50}><Label x={5} y={5} /></Drawing>",
            "Label",
        ),
        (
            "<Drawing width={100} height={50}><Path d=\"Q 1 2\" /></Drawing>",
            "Path",
        ),
        (
            "<Drawing width={0} height={50}><Rect x={0} y={0} width={1} height={1} /></Drawing>",
            "Drawing",
        ),
        (
            "<Drawing width={100} height={50}><Stack><Text>x</Text></Stack></Drawing>",
            "Stack",
        ),
        ("<Rect x={0} y={0} width={5} height={5} />", "Rect"),
        ("<Text color=\"#ff0000\">x</Text>", "Text"),
        (
            "<Drawing width={100} height={50}><Rect x={0} y={0} width={5} height={5} color=\"red\" /></Drawing>",
            "Rect",
        ),
        (
            "<Drawing width={100} height={50}><Rect x={0} y={0} width={5} height={5} color=\"data1\" /></Drawing>",
            "Rect",
        ),
        (
            "<Drawing width={100} height={50}><Circle cx={5} cy={5} r={2} fill=\"red\" /></Drawing>",
            "Circle",
        ),
        (
            "<Drawing width={100} height={50}><Line x1={0} y1={0} x2={5} y2={5} fill=\"data1\" /></Drawing>",
            "Line",
        ),
    ];
    for (body, shape) in cases {
        let mut worker = spawn();
        worker
            .load("app.ts", view_returning(body))
            .expect("the App loads");
        let error = worker
            .open_view(1, &mut NoHost)
            .expect_err(&format!("the render of {body} is refused"));
        assert_eq!(error.kind(), AppErrorKind::Run, "{body}: {error}");
        assert!(error.message().contains(shape), "{body}: {error}");
    }
}

#[test]
fn shapes_and_text_take_the_token_colours_and_render() {
    let body = "<Stack><Text color=\"text\">a</Text><Drawing width={100} height={50}><Rect x={0} y={0} width={100} height={50} fill=\"data1\" stroke=\"text\" onPress={() => {}} /><Circle cx={50} cy={25} r={25} fill=\"success\" /><Line x1={0} y1={0} x2={100} y2={50} stroke=\"danger\" /><Path d=\"M 0 0 L 10 10 Z\" fill=\"warning\" stroke=\"data2\" /><Label x={5} y={5} text=\"hi\" color=\"textMuted\" /></Drawing></Stack>";
    let mut worker = spawn();
    worker
        .load("app.ts", view_returning(body))
        .expect("the App loads");
    let tree = worker
        .open_view(1, &mut NoHost)
        .expect("token colours render");
    assert_eq!(find_node(&tree, "Text").unwrap()["props"]["color"], "text");
    let kinds: Vec<&str> = find_node(&tree, "Drawing").unwrap()["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|shape| shape["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["Rect", "Circle", "Line", "Path", "Label"]);
    let rect = find_node(&tree, "Rect").unwrap();
    assert_eq!(rect["props"]["fill"], "data1");
    assert_eq!(rect["props"]["stroke"], "text");
    assert!(rect["props"]["onPress"]["handler"].is_u64());
    assert_eq!(
        find_node(&tree, "Circle").unwrap()["props"]["fill"],
        "success"
    );
    assert_eq!(
        find_node(&tree, "Line").unwrap()["props"]["stroke"],
        "danger"
    );
    let path = find_node(&tree, "Path").unwrap();
    assert_eq!(path["props"]["fill"], "warning");
    assert_eq!(path["props"]["stroke"], "data2");
    assert_eq!(
        find_node(&tree, "Label").unwrap()["props"]["color"],
        "textMuted"
    );
}
