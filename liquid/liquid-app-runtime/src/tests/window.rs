use super::live::{control, css, dispatch, event, find, run, shown, step};
use serde_json::{Value, json};

fn measured() -> Value {
    let whole = [0; 24];
    let mut boxes = vec![json!(1)];
    boxes.extend(whole.iter().map(|value| json!(value)));
    control(json!({"op": "measure", "render": 1, "boxes": [boxes]}))
}

fn styled(width: u32, height: u32) -> Value {
    control(json!({
        "op": "style", "turn": 1, "version": 1,
        "around": {"width": width, "height": height, "ratio": 2, "dark": false},
    }))
}

fn effect(body: &str) -> String {
    format!(
        r#"import {{ useEffect, useRef, useState }} from "liquid:app";
export default function View() {{
  const held = useRef(null);
  const [said, say] = useState("");
  useEffect(() => {{ const canvas = held.current; {body} }}, []);
  return <main><canvas ref={{held}} width={{60}} height="40" style={{{{ "--ink": "rgb(1 2 3)" }}}} /><p>{{said}}</p></main>;
}}"#
    )
}

fn drawn(answer: &Value) -> Vec<Value> {
    let asks = css(answer)["asks"].as_array().into_iter().flatten();
    asks.filter(|ask| ask[2] == "draw").cloned().collect()
}

#[test]
fn a_canvas_from_a_ref_keeps_its_state_and_sends_what_was_drawn_once() {
    let ui = effect(
        r##"const pen = canvas.getContext("2d");
        say([pen === canvas.getContext("2d"), pen.canvas === canvas, canvas.width, canvas.height, pen.globalAlpha].join());
        pen.fillStyle = getComputedStyle(canvas).getPropertyValue("--ink");
        pen.save(); pen.globalAlpha *= 0.5; pen.fillRect(0, 0, 1, 2); pen.restore(); pen.lineWidth = pen.globalAlpha * 3;
        setTimeout(() => pen.fillRect(4, 4, 1, 1), 100);"##,
    );
    let seen = run(
        &ui,
        &[styled(400, 300), measured(), dispatch(1, json!(null))],
    );
    assert_eq!(shown(&seen[2]), "true,true,60,40,1", "{:?}", seen[2]);
    let first = json!([
        1,
        1,
        "draw",
        60,
        40,
        [50, 1, 0xff01_0203_u32, 23, 4, 0.5, 25, 0, 0, 1, 2, 24, 3, 3]
    ]);
    assert_eq!(drawn(&seen[2]), std::slice::from_ref(&first));
    let next = json!([2, 1, "draw", 60, 40, [25, 4, 4, 1, 1]]);
    assert_eq!(drawn(&seen[3]), [first, next]);
}

#[test]
fn a_property_nobody_sets_leaves_the_colour_as_it_was() {
    let ui = effect(
        r##"const pen = canvas.getContext("2d"); pen.fillStyle = "#010203";
        pen.fillStyle = getComputedStyle(canvas).getPropertyValue("--nowhere"); say(pen.fillStyle);"##,
    );
    let seen = run(&ui, &[styled(400, 300), measured()]);
    assert_eq!(shown(&seen[2]), "#010203", "{:?}", seen[2]);
}

#[test]
fn a_canvas_from_a_ref_stays_within_its_bounds() {
    let refused = [
        (r#"canvas.getContext("webgl");"#, "context \\\"2d\\\""),
        ("canvas.width = 9;", "write width and height on the element"),
        ("canvas.toDataURL();", "cannot read pixels"),
        (
            r#"canvas.getContext("2d").fillRect(NaN, 0, 1, 1);"#,
            "finite number",
        ),
        (
            r#"canvas.getContext("2d").fillStyle = "nonsense";"#,
            "not a colour",
        ),
        (
            r#"const pen = canvas.getContext("2d"); for (let i = 0; i < 20001; i++) pen.beginPath();"#,
            "more than 20000 commands",
        ),
        (
            "getComputedStyle(canvas.parentElement);",
            "takes a <canvas>",
        ),
        (
            r#"getComputedStyle(canvas).getPropertyValue("color");"#,
            "custom properties",
        ),
    ];
    for (body, hint) in refused {
        let seen = run(&effect(body), &[styled(400, 300), measured()]);
        let answer = seen[2].to_string();
        assert!(answer.contains(hint), "{body}: {answer}");
    }
    let wide = effect("canvas.getContext(\"2d\");").replace("{60}", "{600000}");
    let seen = run(&wide, &[styled(400, 300), measured()]);
    assert!(seen[2].to_string().contains("at most 16,777,216 pixels"));
}

#[test]
fn animation_frames_run_once_for_each_beat_until_they_are_cancelled() {
    let ui = effect(
        "let at = 0;
        const step = (now) => { say(`${++at} ${now >= 0}`); if (at < 2) requestAnimationFrame(step); };
        requestAnimationFrame(step); cancelAnimationFrame(requestAnimationFrame(() => say(\"never\")));",
    );
    let beat = |beat: u32| control(json!({"op": "animate", "beat": beat}));
    let seen = run(
        &ui,
        &[styled(400, 300), measured(), beat(1), beat(2), beat(3)],
    );
    let state: Vec<Value> = seen[2..]
        .iter()
        .map(|answer| json!([shown(answer), css(answer)["animate"], css(answer)["beat"]]))
        .collect();
    let wanted = json!([
        ["frame", true, null],
        ["1 true", true, 1],
        ["2 true", false, 2],
        ["frame", false, 3]
    ]);
    assert_eq!(json!(state), wanted, "{seen:?}");
    let many = effect("for (let i = 0; i < 101; i++) requestAnimationFrame(() => {});");
    let seen = run(&many, &[styled(400, 300), measured()]);
    assert!(seen[2].to_string().contains("at most 100 animation frames"));
}

const LISTENS: &str = r##"import { useEffect, useState } from "liquid:app";
export default function View() {
  const [log, say] = useState("");
  useEffect(() => {
    const add = (word) => say((all) => `${all} ${word}`);
    const size = () => add(`${window.innerWidth}x${innerHeight}@${window.devicePixelRatio}`);
    const key = (event) => { add(event.type + event.key); if (event.key === "x") event.preventDefault(); };
    size();
    window.addEventListener("resize", size);
    window.addEventListener("scroll", () => add(`at${window.scrollY}`), { passive: true });
    window.addEventListener("keydown", key);
    window.addEventListener("keydown", key);
    window.addEventListener("keyup", () => window.removeEventListener("keydown", key), { once: true });
  }, []);
  return <main tabIndex={0}><p onKeyDown={(event) => event.stopPropagation()}>{log}</p></main>;
}"##;

#[test]
fn window_hears_keys_of_the_focused_app_its_size_and_how_far_it_is_scrolled() {
    let key = |on: &str, name: &str, target: u64, path: Value| {
        let mut key = step(on, target, path);
        key["value"] = json!({"key": name});
        key["value"]["sent"] = json!({
            "on": on, "target": target, "version": 2, "seq": 1, "path": [], "then": [],
        });
        if key["path"][0].is_null() {
            let mut message = key["value"].clone();
            message["op"] = json!("event");
            return control(message);
        }
        event(&key, &[])
    };
    let seen = run(
        LISTENS,
        &[
            styled(400, 300),
            styled(500, 300),
            styled(500, 300),
            control(json!({"op": "measure", "render": 2, "boxes": [[0, 0, 40]]})),
            key("onKeyDown", "a", 1, json!([])),
            key("onKeyDown", "b", 2, json!([[1]])),
            key("onKeyDown", "x", 1, json!([])),
            key("onKeyUp", "c", 1, json!([])),
            key("onKeyDown", "d", 1, json!([])),
        ],
    );
    let said: Vec<String> = seen.iter().map(shown).collect();
    assert_eq!(
        said[1..],
        [
            " 400x300@2",
            " 400x300@2 500x300@2",
            " 400x300@2 500x300@2",
            " 400x300@2 500x300@2 at40",
            " 400x300@2 500x300@2 at40 keydowna",
            "same",
            " 400x300@2 500x300@2 at40 keydowna keydownx",
            "frame",
            "same",
        ],
    );
    assert_eq!(
        css(&seen[1])["window"],
        json!(["resize", "scroll", "onKeyDown", "onKeyUp"])
    );
    assert_eq!(css(&seen[7])["held"], json!([1]));
    assert_eq!(css(&seen[8])["window"], json!(["resize", "scroll"]));
}

#[test]
fn window_reaches_nothing_an_app_lacks_without_it() {
    let refused = [
        ("window.print()", "Apps cannot print"),
        ("window.localStorage", "keep data in a table of the App"),
        ("window.document", "Apps have no document"),
        ("window.parent", "parent is not defined"),
        ("window.__liquid_view", "is not defined"),
        ("window.fetch", "no internet access"),
        ("window.location", "location is not defined"),
        ("window.shared = 1", "keep shared in a module"),
        (
            "window.addEventListener(\"message\", () => {})",
            "not message; use a prop",
        ),
    ];
    for (body, hint) in refused {
        let seen = run(&effect(body), &[styled(400, 300), measured()]);
        let answer = seen[2].to_string();
        assert!(answer.contains(hint), "{body}: {answer}");
    }
}

const MOUSE: &str = r#"import { useState } from "liquid:app";
export default function View() {
  const [log, say] = useState("");
  const add = (event) => say((all) => `${all} ${event.type}`);
  return <main onMouseDown={add} onPointerDown={add} onMouseUp={add}>
    <b onMouseDown={(event) => { add(event); event.preventDefault(); }}>a</b>
    <i onPointerDown={(event) => event.preventDefault()}>{log}</i>
  </main>;
}"#;

#[test]
fn mouse_events_follow_their_pointer_events_unless_those_are_refused() {
    let press = |on: &str, target: u64, path: Value| event(&step(on, target, path), &[]);
    let seen = run(
        MOUSE,
        &[
            press("onPointerDown", 2, json!([[4], [1]])),
            press("onPointerUp", 2, json!([[3]])),
            press("onPointerDown", 3, json!([[5], [1]])),
            press("onPointerUp", 3, json!([[3]])),
        ],
    );
    let said: Vec<String> = seen.iter().map(shown).collect();
    assert_eq!(said[1], "a pointerdown mousedown mousedown", "{seen:?}");
    assert_eq!(css(&seen[1])["held"], json!([1]));
    assert_eq!(said[2], "a pointerdown mousedown mousedown mouseup");
    assert_eq!(
        said[3],
        "a pointerdown mousedown mousedown mouseup pointerdown"
    );
    assert_eq!(said[4], "same");
    assert!(find(&seen[0]["value"], "none").is_null());
}
