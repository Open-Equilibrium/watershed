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

#[test]
fn elements_of_one_key_have_numbers_of_their_own() {
    fn fields(node: &Value) -> Vec<(u64, String)> {
        let inner = node["children"].as_array().into_iter().flatten();
        let own = (node["type"] == "input").then(|| {
            let number = node["props"]["key"].as_u64().expect("a number");
            (number, node["props"]["value"].to_string())
        });
        own.into_iter().chain(inner.flat_map(fields)).collect()
    }
    for keys in [
        r#""a/2", "a", "a""#,
        r#""/2.a", "a", "a""#,
        r#"".a/2", ".a", ".a""#,
        r#"1, "1", "1/1", 1"#,
        r#""/1.", "", "", "/2.""#,
        r#""1", undefined, "1", 0"#,
    ] {
        let ui = format!(
            "import {{ useState }} from \"liquid:app\";
             export default () => {{ const [step, go] = useState(0);
               return <main onKeyDown={{() => go(step + 1)}}><p>{{step}}</p>{{[{keys}].map((key, at) => <input key={{key}} defaultValue={{`v${{at}}`}} />)}}</main>; }};"
        );
        let seen = run(&ui, &[dispatch(1, json!({"key": "a"}))]);
        let before = fields(&seen[0]["value"]);
        let numbers: std::collections::BTreeSet<u64> = before.iter().map(|held| held.0).collect();
        assert_eq!(
            numbers.len(),
            keys.split(", ").count(),
            "{keys}: {before:?}"
        );
        for (at, (_, value)) in before.iter().enumerate() {
            assert_eq!(value, &format!("\"v{at}\""), "{keys}");
        }
    }
}

#[test]
fn an_observer_starts_with_a_current_layout_and_reports_a_first_miss() {
    let ui = r#"import { useEffect, useRef, useState } from "liquid:app";
export default function View() {
  const inner = useRef(null);
  const [log, setLog] = useState("");
  useEffect(() => {
    setLog("ran ");
    const said = ([entry]) => setLog((all) => `${all}${entry.isIntersecting ? "in" : "out"} `);
    new IntersectionObserver(said, { rootMargin: "200px 0%" }).observe(inner.current);
  }, []);
  return <div>{log}<b ref={inner} /></div>;
}"#;
    let at = |render: u32, y: i32| {
        let mut numbers = [0; 25];
        (numbers[0], numbers[2], numbers[3], numbers[4]) = (1, y, 10, 10);
        (numbers[11], numbers[12], numbers[23], numbers[24]) = (10, 10, -1, -1);
        control(json!({"op": "measure", "render": render, "boxes": [numbers]}))
    };
    let seen: Vec<String> = run(ui, &[at(0, 811), at(99, 811), at(99, 790)])
        .iter()
        .map(shown)
        .collect();
    assert_eq!(seen[1..], ["same", "ran out ", "ran out in "]);
}

#[test]
fn a_view_that_failed_names_its_cause_until_its_state_changes() {
    let ui = r#"import { useEffect, useState } from "liquid:app";
export default () => {
  const [said, say] = useState("");
  useEffect(() => { if (said) throw new Error("effect"); }, [said]);
  return <main onClick={() => say("x")}>{said}</main>;
};"#;
    let around = control(json!({"op": "style", "turn": 1, "version": 1, "around": {}}));
    let seen = run(ui, &[dispatch(1, Value::Null), around]);
    assert!(shown(&seen[1]).contains("effect"), "{seen:?}");
    assert_eq!(seen[2], seen[1], "the cause stays");
    for (markup, hint) in [
        ("<p>{setTimeout(\"x\", 1)}</p>", "takes a function"),
        (
            "<p>{(function down() { return down(); })()}</p>",
            "ui.tsx:2:",
        ),
    ] {
        let ui = format!("export default () =>\n  {markup};");
        let said = shown(&run(&ui, &[])[0]);
        assert!(said.contains(hint), "{markup}: {said}");
    }
}

#[test]
fn a_canvas_reads_its_colours_anew_when_the_theme_changes() {
    let ui = r#"export default () => <canvas draw={(c) => { c.strokeStyle = "light-dark(#000000, #ffffff)"; }} />;"#;
    let around = |dark: bool| {
        control(json!({"op": "style", "turn": 1, "version": 1, "around": {"dark": dark}}))
    };
    let frame = control(
        json!({"op": "frame", "canvas": 0, "frame": {"time": 0, "dt": 0, "width": 9, "height": 9}}),
    );
    let seen = run(ui, &[around(false), frame.clone(), around(true), frame]);
    assert_eq!(seen[4]["value"]["draw"], json!([2, 0xffff_ffff_u32]));
}
