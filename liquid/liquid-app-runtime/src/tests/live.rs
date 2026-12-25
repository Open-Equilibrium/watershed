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

const PARTS: &str = r#"import { useEffect, useRef, useState } from "liquid:app";
function Item({ name }) {
  const [on, setOn] = useState(false);
  return <li onClick={() => setOn(!on)}>{name}{on ? "+" : "-"}</li>;
}
export default function View() {
  const [names, setNames] = useState(["a", "b"]);
  const list = useRef(null);
  const [size, setSize] = useState("");
  useEffect(() => {
    const { width } = list.current.getBoundingClientRect();
    setSize(`${width}/${list.current.scrollHeight}`);
    list.current.scrollTop = list.current.scrollHeight;
    list.current.focus();
  }, [names]);
  return <main>
    <ul ref={list}>{names.map((name) => <Item key={name} name={name} />)}</ul>
    <button onClick={() => setNames(["c", ...names])}>{size}</button>
  </main>;
}"#;

fn measured(render: &Value, width: u64) -> Value {
    let mut numbers = vec![0; 24];
    (numbers[2], numbers[11], numbers[15]) = (width, 50, 200);
    let boxes: Vec<u64> = [vec![1], numbers].concat();
    control(json!({"op": "measure", "render": render, "boxes": [boxes]}))
}

#[test]
fn a_component_keeps_its_state_by_key_and_effects_see_the_layout_of_their_render() {
    let first = run(PARTS, &[]);
    assert_eq!(shown(&first[0]), "a-b-");
    assert_eq!(css(&first[0])["wait"], json!(true));
    let list = &first[0]["value"]["children"][0]["children"][0];
    assert_eq!(list["props"]["ref"], json!(1));
    let seen = run(
        PARTS,
        &[
            measured(&json!(0), 90),
            measured(&css(&first[0])["render"], 100),
            dispatch(1, Value::Null),
            dispatch(3, Value::Null),
        ],
    );
    assert_eq!(shown(&seen[1]), "same", "an older layout starts no effect");
    assert_eq!(shown(&seen[2]), "a-b-100/200");
    let asked: Vec<&Value> = css(&seen[2])["asks"].as_array().unwrap().iter().collect();
    assert_eq!(asked[0], &json!([1, 1, "scroll", null, 150, false]));
    assert_eq!(asked[1], &json!([2, 1, "focus"]));
    assert_eq!(shown(&seen[3]), "a+b-100/200");
    assert_eq!(shown(&seen[4]), "c-a+b-100/200");
}

const WATCHED: &str = r#"import { useEffect, useRef, useState } from "liquid:app";
export default function View() {
  const box = useRef(null);
  const [log, setLog] = useState("");
  useEffect(() => {
    const size = new ResizeObserver(([entry]) => setLog((all) => `${all}w${entry.contentRect.width} `));
    const sight = new IntersectionObserver(([entry]) => setLog((all) => `${all}${entry.isIntersecting ? "in" : "out"} `));
    size.observe(box.current);
    sight.observe(box.current);
    return () => { size.disconnect(); sight.disconnect(); };
  }, []);
  return <div ref={box}>{log}</div>;
}"#;

#[test]
fn observers_report_the_first_state_and_every_change() {
    let look = |width: f64, seen: f64| {
        let mut numbers = vec![0.0; 24];
        (numbers[2], numbers[3], numbers[18], numbers[19]) = (width, 10.0, width, 10.0);
        (numbers[22], numbers[23]) = (if seen > 0.0 { width } else { -1.0 }, seen);
        let boxes: Vec<f64> = [vec![1.0], numbers].concat();
        control(json!({"op": "measure", "render": 99, "boxes": [boxes]}))
    };
    let seen: Vec<String> = run(
        WATCHED,
        &[
            look(40.0, 0.0),
            look(40.0, 5.0),
            look(60.0, 5.0),
            look(60.0, 5.0),
        ],
    )
    .iter()
    .map(shown)
    .collect();
    assert_eq!(
        seen,
        ["", "w40 out ", "w40 out in ", "w40 out in w60 ", "same"]
    );
}

#[test]
fn an_observer_looks_from_its_own_root_and_margin() {
    let ui = r#"import { useEffect, useRef, useState } from "liquid:app";
export default function View() {
  const [box, inner] = [useRef(null), useRef(null)];
  const [log, setLog] = useState("");
  useEffect(() => {
    const said = ([entry]) => setLog((all) => `${all}${entry.isIntersecting ? "in" : "out"} `);
    const sight = new IntersectionObserver(said, OPTIONS);
    sight.observe(inner.current);
    return () => sight.disconnect();
  }, []);
  return <div ref={box}>{log}<b ref={inner} /></div>;
}"#;
    let place = |id: f64, x: f64, y: f64, side: f64| {
        let mut numbers = vec![0.0; 25];
        (numbers[0], numbers[1], numbers[2]) = (id, x, y);
        (numbers[3], numbers[4]) = (side, side);
        (numbers[11], numbers[12]) = (side, side);
        (numbers[23], numbers[24]) = (-1.0, -1.0);
        numbers
    };
    let at = |y: f64, side: f64| {
        let boxes = [place(1.0, 0.0, 0.0, 100.0), place(2.0, 0.0, y, side)];
        control(json!({"op": "measure", "render": 99, "boxes": boxes}))
    };
    let within = |options: &str, side: f64, places: &[f64]| {
        let ui = ui.replace("OPTIONS", options);
        let steps: Vec<_> = places.iter().map(|y| at(*y, side)).collect();
        shown(run(&ui, &steps).last().unwrap())
    };
    let said = |options: &str, places: &[f64]| within(options, 10.0, places);
    assert_eq!(said("{ rootMargin: \"0px\" }", &[50.0]), "out ");
    assert_eq!(said("{ root: box.current }", &[50.0, 150.0]), "in out ");
    let wide = "{ root: box.current, rootMargin: \"0px 0px 100% 0px\" }";
    assert_eq!(said(wide, &[150.0, 211.0]), "in out ");
    assert_eq!(
        said("{ rootMargin: \"200px 0%\" }", &[790.0, 811.0]),
        "in out "
    );
    let most = "{ root: box.current, threshold: [1, 0.6] }";
    assert_eq!(said(most, &[98.0, 97.0, 92.0, 98.0]), "out in out ");
    let whole = "{ root: box.current, threshold: 1 }";
    for (y, side) in [(30.1, 22.7), (30.3, 10.1), (60.3, 22.4)] {
        assert_eq!(within(whole, side, &[y]), "in ", "{y} {side}");
    }
}

#[test]
fn a_failure_names_its_line_and_stays_the_one_that_is_shown() {
    let cases = [
        (
            "onClick={() => {\n  throw new Error(\"mine\"); }}",
            "ui.tsx:5:",
            "mine",
        ),
        (
            "onClick={() => {\n  Promise.reject(new Error(\"lost\")); }}",
            "ui.tsx:5:",
            "lost",
        ),
        (
            "onClick={() => {\n  for (;;) held.turns = 1; }}",
            "ui.tsx:5:",
            "CPU time limit",
        ),
        (
            "onClick={() => {\n  document.title = \"x\"; }}",
            "ui.tsx:5:",
            "Apps set no title",
        ),
        (
            "onClick={() => {\n  setInterval(() => {}, 16); }}",
            "ui.tsx:5:",
            "50 milliseconds",
        ),
        (
            "onClick={() => {\n  held.current.closest(\"p:hover\"); }}",
            "ui.tsx:5:",
            "finds no elements by",
        ),
    ];
    for (prop, place, cause) in cases {
        let ui = format!(
            "import {{ useRef }} from \"liquid:app\";\nexport default () => {{\n  const held = useRef(null);\n  return <button ref={{held}} {prop} />; }};"
        );
        let press = event(&step("onClick", 1, json!([[1]])), &[]);
        let seen = run(&ui, &[press.clone(), press]);
        for answer in &seen[1..] {
            let said = format!("{}{}", shown(answer), css(answer)["asks"]);
            assert!(
                said.contains(place) && said.contains(cause),
                "{prop}: {said}"
            );
        }
    }
    let frame =
        json!({"op": "frame", "canvas": 0, "frame": {"time": 0, "dt": 0, "width": 9, "height": 9}});
    let ui = "export default () => <canvas draw={(c) => {\n  for (;;) c.beginPath(); }} />;";
    let seen = run(ui, &[control(frame.clone()), control(frame)]);
    assert!(shown(&seen[1]).contains("ui.tsx:2:"), "{seen:?}");
    assert_eq!(seen[1], seen[2], "the first cause stays");
}

#[test]
fn a_canvas_knows_the_theme_of_its_element() {
    let ui = r#"import "./look.css";
export default () => <canvas draw={(c, { dark, reduced, style }) => {
  c.fillStyle = style.getPropertyValue("--ink");
  c.strokeStyle = "light-dark(#000000, #ffffff)";
  c.lineWidth = (dark ? 1 : 0) + (reduced ? 2 : 0);
}} />;"#;
    let css = ":root { --ink: #112233 } @media (prefers-color-scheme: dark) { canvas { --ink: #ddeeff } }";
    let around = |dark: bool, reduced: bool| {
        control(
            json!({"op": "style", "turn": 1, "version": 1, "around": {"dark": dark, "reduced": reduced}}),
        )
    };
    let frame = control(
        json!({"op": "frame", "canvas": 0, "frame": {"time": 0, "dt": 0, "width": 9, "height": 9}}),
    );
    let seen = exchange_values(&[
        load(
            "app.ts",
            &[("app.ts", BARE), ("ui.tsx", ui), ("look.css", css)],
        ),
        json!({"op": "open_view", "view": 1}),
        around(false, false),
        frame.clone(),
        around(true, true),
        frame,
    ]);
    assert_eq!(
        seen[3]["value"]["draw"],
        json!([1, 0xff11_2233_u32, 2, 0xff00_0000_u32, 3, 0])
    );
    assert_eq!(
        seen[5]["value"]["draw"],
        json!([1, 0xffdd_eeff_u32, 2, 0xffff_ffff_u32, 3, 3])
    );
}

#[test]
fn effects_run_children_first_and_a_failed_one_stops_the_view_until_its_state_changes() {
    let ui = r#"import { useEffect, useQuery, useState } from "liquid:app";
const log = [];
function Child() { useEffect(() => { log.push("child"); }, []); return <i />; }
export default () => {
  const [said, say] = useState("");
  useEffect(() => { log.push("parent"); say(log.join()); }, []);
  useEffect(() => {
    if (said === "x") throw new Error("effect"); }, [said]);
  return <main onClick={() => say("x")} onKeyDown={() => say("y")}><Child />{said}</main>;
};"#;
    let around = control(json!({"op": "style", "turn": 1, "version": 1, "around": {}}));
    let press = dispatch(1, Value::Null);
    let seen = run(ui, &[press, around, dispatch(2, Value::Null)]);
    assert_eq!(shown(&seen[0]), "child,parent");
    assert!(shown(&seen[1]).contains("ui.tsx:8:"), "{seen:?}");
    assert_eq!(seen[2], seen[1], "the cause stays");
    assert_eq!(shown(&seen[3]), "y");
}

#[test]
fn what_an_app_cannot_use_names_its_line_and_what_to_use_instead() {
    let cases = [
        ("<p>{{ a: 1 }}</p>", "is not something to show"),
        ("<svg><path ref={() => {}} /></svg>", "the <svg>"),
        ("<p ref=\"mine\" />", "useRef(null)"),
        ("<p onScrollEnd={() => {}} />", "use onScroll"),
        (
            "<p>{new IntersectionObserver(() => {}, { rootMargin: \"9em\" })}</p>",
            "sizes in px or %",
        ),
        ("<p>{setTimeout(\"x\", 1)}</p>", "takes a function"),
    ];
    for (markup, hint) in cases {
        let ui = format!("export default () =>\n  {markup};");
        let said = shown(&run(&ui, &[])[0]);
        assert!(said.contains(hint), "{markup}: {said}");
    }
    let many = "import { useRef } from \"liquid:app\";\nfunction Row() { return <p ref={useRef(null)} />; }\nexport default () => <main>{Array.from({ length: 501 }, () => <Row />)}</main>;";
    assert!(shown(&run(many, &[])[0]).contains("500 elements"));
    let timers = "import { useEffect } from \"liquid:app\";\nexport default () => { useEffect(() => { for (let i = 0; i < 101; i++)\n  setTimeout(() => {}, 99); }, []); return <p />; };";
    let said = shown(&run(timers, &[])[0]);
    assert!(
        said.contains("ui.tsx:3:") && said.contains("100 timers"),
        "{said}"
    );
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
