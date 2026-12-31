use super::{BARE, exchange_values, load, text};
use serde_json::{Value, json};

fn opened(ui: &str) -> Vec<Value> {
    vec![
        load("app.ts", &[("app.ts", BARE), ("ui.tsx", ui)]),
        json!({"op": "open_view", "view": 1}),
    ]
}

pub fn dispatch(handler: u64, value: Value) -> Value {
    json!({"op": "render", "view": 1, "method": "dispatch", "args": [handler, value]})
}

pub fn control(message: Value) -> Value {
    dispatch(0, message)
}

pub fn step(on: &str, target: u64, path: Value) -> Value {
    json!({"on": on, "target": target, "path": path, "value": {}})
}

pub fn event(first: &Value, then: &[Value]) -> Value {
    let mut value = first["value"].clone();
    value["sent"] = json!({
        "on": first["on"], "target": first["target"], "version": 1, "seq": 1,
        "path": first["path"].as_array().expect("a path")[1..], "then": then,
    });
    dispatch(first["path"][0][0].as_u64().expect("a handler"), value)
}

pub fn run(ui: &str, messages: &[Value]) -> Vec<Value> {
    let mut requests = opened(ui);
    let styles = |message: &Value| message["args"][1]["op"] == "style";
    let own = messages.first().is_some_and(styles);
    if !own {
        requests.push(control(json!({"op": "style", "around": {}})));
    }
    requests.extend_from_slice(messages);
    let seen = exchange_values(&requests);
    seen[if own { 1 } else { 2 }..].to_vec()
}

fn words(node: &Value) -> String {
    match node {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        node => node["children"]
            .as_array()
            .into_iter()
            .flatten()
            .map(words)
            .collect(),
    }
}

pub fn shown(answer: &Value) -> String {
    let value = &answer["value"];
    let tree = if value["type"] == "frame" {
        &value["tree"]
    } else {
        value
    };
    match value["type"].as_str() {
        Some("same") => "same".into(),
        Some("frame") if tree.is_null() => "frame".into(),
        Some(_) => words(tree),
        None => text(answer.clone()),
    }
}

pub fn css(answer: &Value) -> &Value {
    &answer["value"]["css"]
}

pub fn find<'t>(node: &'t Value, id: &str) -> &'t Value {
    if node["props"]["id"] == id {
        return node;
    }
    let children = node["children"].as_array().into_iter().flatten();
    let mut found = children.map(|child| find(child, id));
    found.find(|found| !found.is_null()).unwrap_or(&Value::Null)
}

const COUNT: &str = r#"import { useState } from "liquid:app";
export default function View() {
  const [count, setCount] = useState(0);
  return <main tabIndex={0} onKeyDown={() => setCount(count + 1)}><p>{count}</p></main>;
}"#;

#[test]
fn quick_keys_each_see_the_state_the_key_before_them_left() {
    let keys = vec![dispatch(1, json!({"key": "a"})); 8];
    let seen: Vec<String> = run(COUNT, &keys).iter().map(shown).collect();
    assert_eq!(seen, ["0", "1", "2", "3", "4", "5", "6", "7", "8"]);
}

const TIMERS: &str = r#"import { useEffect, useInterval, useState } from "liquid:app";
function Clock({ say }) {
  useEffect(() => { const id = setInterval(() => say("tick"), 1000); return () => clearInterval(id); }, []);
  return <i>clock</i>;
}
export default function View() {
  const [said, say] = useState("new");
  const [open, setOpen] = useState(true);
  useInterval(null, 500);
  useInterval(() => say("never"), null);
  return <main>
    <button onClick={() => setTimeout((word) => say(word), 0, "late")}>{said}</button>
    <button onClick={() => clearTimeout(setTimeout(() => say("never"), 100))} />
    <button onClick={async () => { say("wait"); await new Promise((done) => setTimeout(done, 300)); say("done"); }} />
    <button onClick={() => setOpen(false)} />
    {open && <Clock say={say} />}
  </main>;
}"#;

#[test]
fn timers_run_once_or_again_wait_in_a_handler_and_end_with_their_component() {
    let seen = run(
        TIMERS,
        &[
            dispatch(1, Value::Null),
            dispatch(6, Value::Null),
            dispatch(6, Value::Null),
            dispatch(5, Value::Null),
            dispatch(2, Value::Null),
            dispatch(3, Value::Null),
            dispatch(8, Value::Null),
            dispatch(4, Value::Null),
            dispatch(5, Value::Null),
        ],
    );
    let timers: Vec<Value> = seen
        .iter()
        .map(|answer| css(answer)["timers"].clone())
        .collect();
    let said: Vec<String> = seen.iter().map(shown).collect();
    let clock = json!([5, 1000]);
    assert_eq!(
        said,
        [
            "newclock",
            "frame",
            "lateclock",
            "same",
            "tickclock",
            "same",
            "waitclock",
            "doneclock",
            "done",
            "same"
        ],
        "{seen:?}"
    );
    assert_eq!(timers[0], json!([clock]));
    assert_eq!(timers[1], json!([clock, [6, 50, 1]]));
    assert_eq!(timers[2], json!([clock]));
    assert_eq!(timers[6], json!([clock, [8, 300, 1]]));
    assert_eq!(timers[8], json!([]));
}

const BUBBLE: &str = r#"import { useState } from "liquid:app";
export default function View() {
  const [log, setLog] = useState("");
  const add = (word) => (event) => setLog((all) => `${all}${word}${event.target === event.currentTarget ? "!" : ""} `);
  return <main onClick={add("main")} onSubmit={add("submit")}>
    <p id="stop" onClick={(event) => { event.stopPropagation(); add(event.target.id)(event); }}><b>a</b></p>
    <button onClick={(event) => event.preventDefault()}>b</button>
    <i onKeyDown={(event) => { if (event.key === "x") event.preventDefault(); }}>{log}</i>
  </main>;
}"#;

#[test]
fn events_climb_until_they_are_stopped_and_their_default_can_be_refused() {
    let default = |mut step: Value| {
        step["default"] = json!(true);
        step
    };
    let key = |name: &str| {
        let mut key = step("onKeyDown", 5, json!([[5]]));
        key["value"] = json!({"key": name});
        event(&key, &[default(step("onClick", 5, json!([[1]])))])
    };
    let seen: Vec<String> = run(
        BUBBLE,
        &[
            event(&step("onClick", 3, json!([[3], [1]])), &[]),
            event(&step("onClick", 1, json!([[1]])), &[]),
            event(
                &step("onClick", 4, json!([[4], [1]])),
                &[default(step("onSubmit", 1, json!([[2]])))],
            ),
            key("x"),
            key("y"),
        ],
    )
    .iter()
    .map(shown)
    .collect();
    assert_eq!(seen[0], "ab");
    assert_eq!(seen[1], "ab ", "the target's id is empty for <b>");
    assert_eq!(seen[2], "ab main! ");
    assert_eq!(seen[3], "ab main! main ");
    assert_eq!(seen[4], "same");
    assert_eq!(seen[5], "ab main! main main ");
}
