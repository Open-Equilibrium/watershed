use super::live::{control, css, event, run, shown, step};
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
    css(answer)["draws"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_canvas_from_a_ref_stays_within_its_bounds() {
    let refused = [
        (r#"canvas.getContext("webgl");"#, "context \\\"2d\\\""),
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

const WRITES: &str = r##"import { useEffect, useLayoutEffect, useState } from "liquid:app";
let ran = "";
export default function View() {
  const [wide] = useState(() => window.innerWidth);
  const [log, say] = useState("nothing");
  useLayoutEffect(() => { ran += `layout${wide} `; }, []);
  useEffect(() => { ran += `effect${wide} `; say(ran); }, []);
  return <main ref={(node) => { if (node) ran += "ref "; }}><p>{log}</p></main>;
}"##;

#[test]
fn a_view_starts_its_effects_once_and_with_the_size_it_really_has() {
    let seen = run(WRITES, &[styled(500, 300), styled(600, 300)]);
    assert_eq!(shown(&seen[0]), "nothing", "{seen:?}");
    let measured = control(json!({"op": "measure", "render": 1, "boxes": []}));
    let early = run(WRITES, std::slice::from_ref(&measured));
    assert!(shown(&early[1]).starts_with("ref layout800"), "{early:?}");
    let again = control(json!({"op": "measure", "render": 2, "boxes": []}));
    let last = run(WRITES, &[styled(500, 300), measured, again]);
    let said: Vec<String> = last.iter().map(shown).collect();
    assert!(
        said.contains(&"ref layout500 effect500 ".into()),
        "{said:?}"
    );
    assert!(!said.iter().any(|said| said.contains("800")), "{said:?}");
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
        (
            "document.body",
            "the document of an App has no body; style body in a .css file",
        ),
        (
            "document.createElement(\"div\")",
            "makes only a \\\"canvas\\\" to draw on out of sight; render a <div>",
        ),
        (
            "document.getElementsByTagName(\"p\")",
            "put a ref on the element",
        ),
        (
            "document.documentElement.style.color = \"red\"",
            "set ref.current.style",
        ),
        ("document.createRange()", "use state, className and ref"),
        ("window.parent", "parent is not defined"),
        ("window.__liquid_view", "is not defined"),
        ("window.fetch", "no internet access"),
        ("window.location", "location is not defined"),
        ("window.shared = 1", "keep shared in a module"),
        (
            "window.addEventListener(\"message\", () => {})",
            "not message; use a prop",
        ),
        ("canvas.addEventListener(\"change\", () => {})", "use input"),
        (
            "document[\"getElement\" + \"ById\"](\"a\")",
            "write document.getElementById(id)",
        ),
        (
            "const error = { get message() { Promise.reject(new Error(\"inner\")); return \"outer\"; } }; Promise.reject(error)",
            "Error: inner",
        ),
    ];
    for (body, hint) in refused {
        let seen = run(&effect(body), &[styled(400, 300), measured()]);
        let answer = seen[2].to_string();
        assert!(answer.contains(hint), "{body}: {answer}");
    }
}

fn painted(count: usize, body: &str) -> String {
    format!(
        r#"import {{ useEffect, useRef }} from "liquid:app";
const paint = (pen, turn) => {{ {body} }};
export default function View() {{
  const held = useRef([]);
  const all = (turn) => held.current.forEach((canvas) => paint(canvas.getContext("2d"), turn));
  useEffect(() => {{ all(1); }}, []);
  return <main onClick={{() => all(2)}} onDoubleClick={{() => all(3)}}>
    {{Array.from({{ length: {count} }}, (_, at) => <canvas key={{at}} ref={{(node) => {{ if (node) held.current[at] = node; }}}} />)}}
  </main>;
}}"#
    )
}

#[test]
fn drawings_an_app_gives_at_once_have_a_limit() {
    let ui = painted(
        3,
        "for (let i = 0; i < 19000; i++) pen.fillRect(turn, 0, 1, 1);",
    );
    let seen = run(&ui, &[styled(400, 300), measured()]);
    let said = shown(&seen[2]);
    assert!(said.contains("more than 40000 commands"), "{said}");
}

#[test]
fn a_drawing_written_by_hand_brings_no_svg_file() {
    let ui = painted(1, "pen.out.push(47, \"a.SVG\", 0, 0, 1, 1);");
    let seen = run(&ui, &[styled(400, 300), measured()]);
    let said = css(&seen[2])["asks"].to_string();
    assert!(said.contains("no SVG file"), "{said}");
}

#[test]
fn a_drawing_or_a_message_with_missing_parts_is_an_error_and_ends_no_worker() {
    let frame = json!({"op": "frame", "canvas": 0, "frame": [1]});
    let sent =
        json!({"on": "onClick", "target": 1, "version": 1, "seq": 1, "path": [], "then": [7, []]});
    let ui = painted(
        1,
        "pen.out.push(1, { kind: \"linear\", line: [0, 0, 1, 1], stops: [[0]] });",
    );
    let messages = [
        styled(400, 300),
        measured(),
        control(frame),
        control(json!({"op": "event", "sent": sent})),
        styled(500, 300),
    ];
    let seen = run(&ui, &messages);
    assert_eq!(seen.len(), 6);
    let said = css(&seen[2])["asks"].to_string();
    assert!(said.contains("addColorStop"), "{said}");
    assert!(shown(&seen[3]).contains("names its canvas"), "{seen:?}");
    let odd = painted(1, "pen.width = {};");
    let seen = run(&odd, &[styled(400, 300), measured()]);
    let said = css(&seen[2])["asks"].to_string();
    assert!(said.contains("whole pixels"), "{said}");
}

#[test]
fn a_rejection_whose_words_reject_again_is_told_once() {
    let ui = effect(
        r#"const error = { get message() { Promise.reject(new Error("inner")); return "outer"; } };
        Promise.reject(error);"#,
    );
    let seen = run(&ui, &[styled(400, 300), measured()]);
    let said = seen[2].to_string();
    assert!(said.contains("inner") || said.contains("outer"), "{said}");
}

#[test]
fn canvases_out_of_sight_have_the_bounds_of_shown_ones_and_leave_when_unused() {
    let make = "const make = (size) => { const c = document.createElement(\"canvas\"); c.width = c.height = size; c.getContext(\"2d\").fillRect(0, 0, 1, 1); return c; };";
    let told = |body: &str| {
        let seen = run(
            &effect(&format!("{make} {body}")),
            &[styled(400, 300), measured()],
        );
        assert_eq!(seen.len(), 3, "{body}");
        seen[2].clone()
    };
    for (body, hint) in [
        (
            "const all = []; for (let i = 0; i < 600; i++) all.push(make(1));",
            "at most 500 elements",
        ),
        (
            "const all = []; for (let i = 0; i < 5; i++) all.push(make(4096));",
            "at most 67,108,864 pixels together",
        ),
        ("make(4097);", "at most 16,777,216 pixels"),
        (
            "canvas.getContext(\"2d\").drawImage(make(4), 0, 0, 1, 1, 0, 0, 1, 1);",
            "drawImage takes image, x, y, width, height",
        ),
    ] {
        let answer = told(body).to_string();
        assert!(answer.contains(hint), "{body}: {answer}");
    }
    let many = told(
        "const pen = canvas.getContext(\"2d\"); for (let i = 0; i < 1200; i++) pen.drawImage(make(1024), 0, 0); say(\"all\");",
    );
    assert_eq!(shown(&many), "all", "{many}");
    let mut alive = std::collections::BTreeSet::new();
    let (mut most, mut taken) = (0, 0);
    for draw in drawn(&many) {
        for part in draw[4].as_array().unwrap().chunk_by(|_, next| *next != 57) {
            if part[0] == 57 {
                assert!(alive.contains(&part[1].as_i64().unwrap()), "{draw}");
                taken += 1;
            }
        }
        match (draw[1].as_i64().unwrap(), draw[2] == 0) {
            (id, true) => assert!(alive.remove(&id)),
            (id, false) => _ = alive.insert(id),
        }
        most = most.max(alive.len());
    }
    assert_eq!(taken, 1200);
    assert!((2..=65).contains(&most), "{most} canvases at once");
}

#[test]
fn an_element_is_found_by_its_id_measured_from_the_start() {
    let ui = r#"import { useEffect, useRef, useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("");
  const held = useRef(null);
  useEffect(() => {
    const at = document.getElementById("there");
    say([at === held.current, at.className, document.getElementById("two").getBoundingClientRect().top, document.getElementById("nowhere"), document.getElementById("")].join());
  }, []);
  return <main><i id="there" className="a" ref={held}>x</i><b id="two">y</b><p>{said}</p></main>;
}"#;
    let mut boxes = Vec::new();
    for id in [1, 2] {
        let mut place = vec![json!(id)];
        place.extend((0..24).map(|at| json!(at * id)));
        boxes.push(json!(place));
    }
    let measured = control(json!({"op": "measure", "render": 1, "boxes": boxes}));
    let seen = run(ui, &[styled(400, 300), measured]);
    assert_eq!(shown(&seen[2]), "xytrue,a,2,,", "{:?}", seen[2]);
}

#[test]
fn a_ref_canvas_and_its_page_answer_as_in_a_browser() {
    let ui = effect(
        r##"const pen = canvas.getContext("2d");
        pen.putImageData(pen.createImageData(2, 1), 1.7, 0);
        pen.fillStyle = "#010203";
        pen.fillStyle = getComputedStyle(canvas).getPropertyValue("--nowhere");
        say([pen.fillStyle, document.documentElement.scrollHeight].join());"##,
    );
    let seen = ready(&ui);
    assert_eq!(shown(&seen[2]), "#010203,300", "{:?}", seen[2]);
    assert_eq!(drawn(&seen[2])[0][4][2], json!(1));
    let stamps = effect(
        r#"const off = document.createElement("canvas");
        const [stamp, pen] = [off.getContext("2d"), canvas.getContext("2d")];
        stamp.fillRect(0, 0, 1, 1); pen.drawImage(off, 0, 0);
        stamp.fillRect(1, 0, 1, 1); pen.drawImage(off, 2, 2);"#,
    );
    let seen = ready(&stamps);
    assert_eq!(drawn(&seen[2]).len(), 4, "{:?}", seen[2]);
}

#[test]
fn a_refused_or_stopped_event_reaches_nothing_further() {
    let refuses = r#"import { useState } from "liquid:app";
export default function View() {
  const [log, say] = useState("");
  const add = ({ type }) => say((all) => `${all}${type} `);
  return <main onPointerDown={add} onMouseUp={add}><i onPointerDown={(event) => event.preventDefault()}>{log}</i></main>;
}"#;
    let press = |on: &str, path: Value| event(&step(on, 2, path), &[]);
    let down = press("onPointerDown", json!([[3], [1]]));
    let seen = run(refuses, &[down, press("onPointerUp", json!([[2]]))]);
    assert_eq!([1, 2].map(|at| shown(&seen[at])), ["pointerdown ", "same"]);
    let stops = effect(
        r#"canvas.addEventListener("pointerdown", (event) => { say("first"); event.stopImmediatePropagation(); });
        canvas.addEventListener("pointerdown", () => say("second"));"#,
    );
    let down = event(&step("onPointerDown", 1, json!([[1]])), &[]);
    let seen = run(&stops, &[styled(400, 300), measured(), down]);
    assert_eq!(shown(&seen[3]), "first", "{seen:?}");
}

fn ready(ui: &str) -> Vec<Value> {
    run(ui, &[styled(400, 300), measured()])
}
