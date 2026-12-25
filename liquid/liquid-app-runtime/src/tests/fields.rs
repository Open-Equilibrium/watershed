use super::live::{control, css, find, run, shown};
use super::{BARE, exchange_values, load};
use serde_json::{Value, json};

fn heard(node: &Value, id: &str, on: &str) -> Option<Vec<Value>> {
    let own = node["props"][on]["handler"].as_u64();
    let own = own.map(|handler| json!([handler, 0, 0, 0, 0]));
    if node["props"]["id"] == id {
        return Some(own.into_iter().collect());
    }
    let children = node["children"].as_array().into_iter().flatten();
    let mut path = children.filter_map(|child| heard(child, id, on)).next()?;
    path.extend(own);
    Some(path)
}

fn sent(on: &str, node: &Value, path: Vec<Value>, version: u64, value: &Value) -> Value {
    let mut value = value.clone();
    let target = &node["id"];
    value["op"] = json!("event");
    value["sent"] =
        json!({"on": on, "target": target, "version": version, "seq": 1, "path": path, "then": []});
    control(value)
}

fn tree(answer: &Value) -> &Value {
    match answer["value"]["type"].as_str() {
        Some("frame") => &answer["value"]["tree"],
        _ => &answer["value"],
    }
}

fn acts(ui: &str, steps: &[(&str, &str, Value)]) -> Vec<Value> {
    let mut sends = Vec::new();
    let mut seen = run(ui, &sends);
    for (on, target, value) in steps {
        let version = seen
            .iter()
            .filter_map(|answer| css(answer)["version"].as_u64());
        let version = version.max().unwrap_or(1);
        let mut shown = seen.iter().rev().map(tree);
        let shown = shown
            .find(|tree| !find(tree, target).is_null())
            .expect(target);
        let path = heard(shown, target, on).unwrap_or_default();
        sends.push(sent(on, find(shown, target), path, version, value));
        seen = run(ui, &sends);
    }
    for at in 1..seen.len() {
        assert_ne!(seen[at]["status"], "error", "{}", seen[at]);
        let asks = css(&seen[at])["asks"].to_string();
        assert!(!asks.contains("\"failed\""), "{asks}");
        if tree(&seen[at])["id"].is_null() {
            let mut kept = tree(&seen[at - 1]).clone();
            for (name, value) in css(&seen[at]).as_object().into_iter().flatten() {
                kept["css"][name] = value.clone();
            }
            seen[at]["value"] = kept;
        }
    }
    seen
}

fn state(answer: &Value, id: &str) -> Value {
    find(tree(answer), id)["props"].clone()
}

fn says(ui: &str, steps: &[(&str, &str, Value)]) -> Vec<String> {
    acts(ui, steps)
        .iter()
        .map(|answer| shown(&json!({"value": find(tree(answer), "said")})))
        .collect()
}

const FORM: &str = r##"import { useState, useRef } from "liquid:app";
export default function View() {
  const [said, say] = useState([]);
  const tell = (text) => say((before) => [...before, text]);
  const form = useRef(null);
  const send = (event) => {
    tell([...new FormData(event.currentTarget, event.submitter)].map((pair) => pair.join("=")).join("&"));
  };
  return <main>
    <form ref={form} onSubmit={send} onReset={() => tell("reset")} onInvalid={() => tell("never")}>
      <input id="mail" name="mail" type="email" required defaultValue="a@b" onInvalid={() => tell("bad")} />
      <input id="yes" name="yes" type="checkbox" value="1" />
      <fieldset disabled><legend><input name="kept" defaultValue="k" /></legend><input name="off" defaultValue="o" /></fieldset>
      <select name="many" multiple defaultValue={["a", "c"]}><option>a</option><option>b</option><option>c</option></select>
      <textarea name="long" defaultValue={"x\ny"} />
      <button id="go" name="by" value="go">Go</button>
      <button id="back" type="reset">Back</button>
    </form>
    <button id="out" onClick={() => form.current.requestSubmit()}>From outside</button>
    <p id="said">{said.join("; ")}</p>
  </main>;
}"##;

#[test]
fn a_form_submits_its_checked_values_to_the_app_only_and_resets() {
    let rest = "kept=k&many=a&many=c&long=x\ny";
    let seen = says(
        FORM,
        &[
            ("onClick", "go", json!({})),
            ("onInput", "mail", json!({"value": "nope"})),
            ("onEnter", "mail", json!({})),
            ("onInput", "mail", json!({"value": "c@d"})),
            ("onClick", "yes", json!({})),
            ("onEnter", "mail", json!({})),
            ("onClick", "back", json!({})),
            ("onClick", "out", json!({})),
        ],
    );
    let said = |parts: &[&str]| parts.join("; ").replace("REST", rest);
    let (first, bad) = ("mail=a@b&REST&by=go", "bad");
    let typed = "mail=c@d&yes=1&REST&by=go";
    let past = [first, bad, typed, "reset", "mail=a@b&REST"];
    let expected = [0, 1, 1, 2, 2, 2, 3, 4, 5].map(|count| said(&past[..count]));
    assert_eq!(seen, expected);
}

const LOOSE: &str = r#"
export default function View() {
  return <main>
    <input id="word" defaultValue="start" />
    <input id="tick" type="checkbox" defaultChecked />
    <label id="named"><input id="other" type="checkbox" /> Other</label>
    <input id="one" type="radio" name="group" value="1" defaultChecked />
    <input id="two" type="radio" name="group" value="2" />
    <select id="pick" defaultValue="b"><option>a</option><option value="b">B</option></select>
    <details id="more"><summary id="summary">More</summary><p>Text</p></details>
    <input id="held" value="held" />
    <input id="fixed" type="checkbox" checked={false} />
  </main>;
}"#;

#[test]
fn fields_without_code_keep_what_people_enter_and_controlled_ones_go_back() {
    let seen = acts(
        LOOSE,
        &[
            ("onInput", "word", json!({"value": "typed"})),
            ("onClick", "tick", json!({})),
            ("onClick", "named", json!({})),
            ("onClick", "two", json!({})),
            ("onInput", "pick", json!({"value": "a"})),
            ("onClick", "summary", json!({})),
            ("onInput", "held", json!({"value": "other"})),
            ("onClick", "fixed", json!({})),
        ],
    );
    assert_eq!(state(&seen[0], "word")["value"], "start", "{seen:?}");
    assert_eq!(state(&seen[1], "word")["value"], "typed");
    assert_eq!(state(&seen[0], "tick")["checked"], true);
    assert_eq!(state(&seen[2], "tick")["checked"], false);
    assert_eq!(state(&seen[3], "other")["checked"], true);
    assert_eq!(state(&seen[4], "one")["checked"], false);
    assert_eq!(state(&seen[4], "two")["checked"], true);
    assert_eq!(state(&seen[0], "pick")["value"], "b");
    assert_eq!(state(&seen[5], "pick")["value"], "a");
    assert_eq!(state(&seen[6], "more")["open"], true);
    assert_eq!(state(&seen[7], "held")["value"], "held");
    assert_eq!(state(&seen[8], "fixed")["checked"], false);
    assert_eq!(shown(&seen[0]), " OtheraBMoreText");
}

const CASES: &str = r#"
number | {} | 1e3 | 1e3 |
number | {} | 1.5 | 1.5 | Please enter a valid value. The two nearest valid values are 1 and 2.
number | {"min":2,"max":10,"step":3} | 6 | 6 | Please enter a valid value. The two nearest valid values are 5 and 8.
number | {"min":2,"max":10,"step":3} | 11 | 11 | Value must be less than or equal to 10.
number | {"required":true} | abc |  | Please fill out this field.
range | {} | 150 | 100 |
range | {"min":0,"max":10,"step":4} | 9 | 8 |
date | {} | 2024-02-30 |  |
date | {"min":"2024-01-10","step":7} | 2024-01-12 | 2024-01-12 | Please enter a valid value. The two nearest valid values are 01/10/2024 and 01/17/2024.
time | {"max":"17:00"} | 18:00 | 18:00 | Value must be 5:00 PM or earlier.
datetime-local | {"min":"2024-01-01T00:00"} | 2023-12-31T23:59 | 2023-12-31T23:59 | Value must be 01/01/2024, 12:00 AM or later.
month | {"min":"2024-02"} | 2024-01 | 2024-01 | Value must be February 2024 or later.
week | {"max":"2024-W10"} | 2024-W11 | 2024-W11 | Value must be Week 10, 2024 or earlier.
week | {} | 2024-W53 |  |
color | {} | red | #ff0000 |
color | {} | bogus | #000000 |
email | {} | a | a | Please include an '@' in the email address. 'a' is missing an '@'.
email | {} | a@.b | a@.b | '.' is used at a wrong position in '.b'.
email | {"multiple":true} | a@b, c@d | a@b,c@d |
url | {} | x | x | Please enter a URL.
url | {} | mailto:a | mailto:a |
text | {"pattern":"[a-z]+"} | ab1 | ab1 | Please match the requested format.
text | {"required":true} |  |  | Please fill out this field."#;

const VALID: &str = r#"import { useState } from "liquid:app";
const CASES = [];
export default function View() {
  const [said, say] = useState("");
  const fields = [];
  const look = () => say(fields.map((field, at) => {
    field.value = CASES[at][2];
    return `${field.value} | ${field.validationMessage} ${field.validity.valid} ${field.checkValidity()}`;
  }).join("\n"));
  return <main>
    <button id="look" onClick={look} />
    {CASES.map(([type, props], at) => <input key={at} type={type} {...props} ref={(field) => { if (field) fields[at] = field; }} />)}
    <p id="said">{said}</p>
  </main>;
}"#;

#[test]
fn typed_fields_clean_and_check_their_values_as_chromium_does() {
    let rows: Vec<Vec<&str>> = CASES
        .lines()
        .skip(1)
        .map(|row| row.split('|').map(str::trim).collect())
        .collect();
    let props = |row: &Vec<&str>| serde_json::from_str::<Value>(row[1]).expect("props");
    let given: Vec<Value> = rows
        .iter()
        .map(|row| json!([row[0], props(row), row[2]]))
        .collect();
    let ui = VALID.replace("CASES = []", &format!("CASES = {}", json!(given)));
    let seen = says(&ui, &[("onClick", "look", json!({}))]);
    let expected: Vec<String> = rows
        .iter()
        .map(|row| (row, row[4].is_empty()))
        .map(|(row, valid)| format!("{} | {} {valid} {valid}", row[3], row[4]))
        .collect();
    assert_eq!(seen[1].lines().collect::<Vec<_>>(), expected);
}

const REFS: &str = r##"import { createContext, forwardRef, memo, useCallback, useContext, useEffect, useId, useImperativeHandle, useLayoutEffect, useReducer, useRef, useState } from "liquid:app";
const Unit = createContext("none");
const Name = forwardRef((props, ref) => {
  const field = useRef(null);
  useImperativeHandle(ref, () => ({ all: () => { field.current.focus(); field.current.select(); } }), []);
  return <input ref={field} defaultValue="abc" {...props} />;
});
const Shown = memo(({ children }) => <b>{useContext(Unit)}{children}</b>);
export default function View() {
  const [count, send] = useReducer((held, by) => held + by, 1, (start) => start * 10);
  const [order, setOrder] = useState([]);
  const [first, second] = [useId(), useId()];
  const name = useRef(null);
  const later = useCallback(() => setOrder((held) => [...held, "effect"]), []);
  useEffect(later, []);
  useLayoutEffect(() => setOrder((held) => [...held, "layout"]), []);
  return <main>
    <Name ref={name} id="name" />
    <button id="add" onClick={() => { send(1); send(2); name.current.all(); }} />
    <Unit.Provider value="km"><p id="said">{count} {order.join()} <Shown>!</Shown> {`${first !== second && first.length > 2}`}</p></Unit.Provider>
    <Shown>?</Shown>
  </main>;
}"##;

#[test]
fn react_names_share_values_run_in_order_and_reach_into_fields() {
    let laid = control(json!({"op": "measure", "render": 1, "boxes": []}));
    let first = run(REFS, &[laid]);
    let seen = acts(REFS, &[("onClick", "add", json!({}))]);
    let said = |answer: &Value| shown(&json!({"value": find(tree(answer), "said")}));
    assert_eq!(said(&first[1]), "10 layout,effect km! true", "{first:?}");
    assert_eq!(said(&seen[1]), "13  km! true");
    let asks = css(&seen[1])["asks"].as_array().expect("asks");
    let asked: Vec<_> = asks.iter().map(|ask| (&ask[2], &ask[3], &ask[4])).collect();
    let [none, from, to] = [Value::Null, json!(0), json!(3)];
    assert_eq!(
        asked,
        [
            (&json!("focus"), &none, &none),
            (&json!("select"), &from, &to)
        ]
    );
}

const LAYERS: &str = r#"import { useRef, useState } from "liquid:app";
export default function View() {
  const [log, setLog] = useState([]);
  const say = (text) => setLog((held) => [...held, text]);
  const ask = useRef(null);
  return <main>
    <details id="a" name="set" open onToggle={(event) => say(`a ${event.newState}`)}><summary id="sa">A</summary></details>
    <details id="b" name="set" onToggle={(event) => say(`b ${event.newState}`)}><summary id="sb">B</summary></details>
    <button id="open" onClick={() => ask.current.showModal()}>Open</button>
    <dialog id="ask" ref={ask} onCancel={() => say("cancel")} onClose={(event) => say(`close ${event.currentTarget.returnValue}`)}>
      <form method="dialog"><button id="yes" value="yes">Yes</button></form>
    </dialog>
    <p id="said">{log.join(", ")}</p>
  </main>;
}"#;

#[test]
fn details_open_one_of_their_name_and_a_dialog_closes_by_form_or_escape() {
    let seen = acts(
        LAYERS,
        &[
            ("onClick", "sb", json!({})),
            ("onClick", "open", json!({})),
            ("onClick", "yes", json!({})),
            ("onClick", "open", json!({})),
            ("onEscape", "yes", json!({})),
        ],
    );
    let open = |at: usize| ["a", "b", "ask"].map(|id| state(&seen[at], id)["open"] == true);
    let states = [0, 1, 2, 3, 4, 5].map(open);
    let (a, b) = ([true, false, false], [false, true, false]);
    let shown = [false, true, true];
    assert_eq!(states, [a, b, shown, b, shown, b]);
    let said = &find(tree(&seen[5]), "said")["children"][0];
    assert_eq!(said, "b open, a closed, close yes, cancel, close yes");
}

#[test]
fn use_reads_a_context_and_refuses_a_promise() {
    let ui = |given: &str| {
        format!(
            r#"import {{ createContext, use }} from "liquid:app";
const Unit = createContext("m");
const Shown = () => <p id="said">{{use({given})}}</p>;
export default () => <Unit value="km"><Shown /></Unit>;"#
        )
    };
    let shows = &run(&ui("Unit"), &[])[0];
    assert_eq!(find(tree(shows), "said")["children"][0], "km", "{shows}");
    let refused = run(&ui("Promise.resolve(1)"), &[])[0].to_string();
    assert!(refused.contains("useQuery"), "{refused}");
}

#[test]
fn a_function_ref_may_return_what_undoes_it() {
    let ui = r#"import { useState } from "liquid:app";
const seen = [];
export default function View() {
  const [on, set] = useState(true);
  const [clean] = useState(() => (node) => { seen.push(node ? "in" : "null"); return () => seen.push("out"); });
  const [plain] = useState(() => (node) => { seen.push(node ? "set" : "unset"); });
  const [, show] = useState(0);
  return <main>{on && <i ref={clean} />}{on && <b ref={plain} />}
    <button id="drop" onClick={() => set(false)} /><button id="say" onClick={() => show(1)} /><p id="said">{seen.join()}</p></main>;
}"#;
    let steps = [
        ("onClick", "drop", json!({})),
        ("onClick", "say", json!({})),
    ];
    assert_eq!(says(ui, &steps)[2], "in,set,out,unset");
}

#[test]
fn a_link_goes_to_a_place_in_the_app_and_nowhere_else() {
    let ui = r##"export default () => <main>
  <a id="far" href="https://example.com/x">x</a><a id="near" href="#part%20two">y</a>
  <a id="off" href="#held" onClick={(event) => event.preventDefault()}>z</a><a id="top" href="#">t</a>
  <details id="held"><summary>s</summary><p id="part two">here</p></details></main>;"##;
    let steps = ["far", "near", "off", "top"].map(|id| ("onClick", id, json!({})));
    let seen = acts(ui, &steps);
    let asked: Vec<Vec<Value>> = seen[1..]
        .iter()
        .map(|answer| {
            let asks = css(answer)["asks"].as_array().cloned().unwrap_or_default();
            asks.iter().map(|ask| ask[2].clone()).collect()
        })
        .collect();
    assert_eq!(asked[0], [json!(null); 0]);
    assert_eq!(asked[1], ["reveal", "focus"]);
    assert_eq!(state(&seen[2], "held")["open"], true, "{}", seen[2]);
    assert_eq!(asked[2], asked[1], "nothing new");
    assert_eq!(asked[3], ["reveal", "focus", "reveal", "focus"]);
}

#[test]
fn drawings_take_patterns_and_filters_and_name_what_is_missing() {
    let drawing = |inside: &str| {
        let ui = format!("export default () => <svg viewBox=\"0 0 9 9\">{inside}</svg>;");
        Value::from(run(&ui, &[])).to_string()
    };
    let text = drawing(
        r##"<defs><pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="50%" height="2" /></pattern>
<filter id="f"><feDropShadow dx={1} stdDeviation="2" floodColor="red" floodOpacity=".5" /></filter></defs>
<rect fill="url(#p)" filter="url(#f)" /><circle filter="blur(2px)" fill="context-stroke" />"##,
    );
    for part in [
        "\"flood-color\":\"#ff0000",
        "\"flood-opacity\":0.5",
        "[\"url\",\"f\"]",
        "[\"blur\",2.0]",
        "context-stroke",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    for (inside, hint) in [
        ("<feTurbulence />", "picture with the noise"),
        (
            "<feComposite operator=\"arithmetic\" />",
            "for an inner shadow",
        ),
        ("<feBlend mode=\"mix\" />", "use normal, multiply"),
        ("<rect filter=\"wobble(2px)\" />", "blur()"),
    ] {
        let problem = drawing(inside);
        assert!(problem.contains(hint), "{problem}");
    }
}

#[test]
fn a_press_on_its_way_reaches_its_own_row_after_the_rows_change() {
    let ui = r#"import { useState } from "liquid:app";
export default function View() {
  const [rows, setRows] = useState(["a", "b", "c"]);
  const [said, say] = useState("");
  return <main><i id="new" onClick={() => setRows(["n", ...rows])} /><i id="cut" onClick={() => setRows(rows.slice(1))} /><i id="turn" onClick={() => setRows([...rows].reverse())} />
    <ul onClick={(event) => say(`pressed ${event.target.id}`)}>{rows.map((row) => <li key={row} id={row}>{row}</li>)}</ul><p id="said">{said}</p></main>;
}"#;
    let first = run(ui, &[]);
    let old = tree(&first[0]);
    let version = css(&first[0])["version"].as_u64().expect("a version");
    let press = |id: &str, version: u64| {
        let path = heard(old, id, "onClick").expect(id);
        sent("onClick", find(old, id), path, version, &json!({}))
    };
    for (change, row, said) in [
        ("new", "b", "pressed b"),
        ("cut", "b", "pressed b"),
        ("turn", "a", "pressed a"),
        ("turn", "c", "pressed c"),
    ] {
        let seen = run(ui, &[press(change, version), press(row, version)]);
        assert_eq!(
            find(tree(&seen[2]), "said")["children"][0],
            said,
            "{change}"
        );
        let seen = run(ui, &[press(change, version), press(row, version + 9)]);
        let said = &find(tree(&seen[2]), "said")["children"][0];
        assert_eq!(said, "pressed ", "{change}");
    }
}

#[test]
fn the_app_names_the_container_sizes_it_still_knows() {
    let ui = r#"import { useState } from "liquid:app";
export default function View() {
  const [step, go] = useState(0);
  return <main>{step === 1 && <p>new</p>}<button id="on" onClick={() => go(step + 1)} />{step < 2 ? <section id="a" /> : <p />}{step < 2 ? null : <section id="b" />}</main>;
}"#;
    let first = run(ui, &[]);
    let id = |answer: &Value, name: &str| find(tree(answer), name)["id"].to_string();
    let mut told = json!({});
    told[id(&first[0], "a")] = json!([200.5, 30.0]);
    let mut requests = vec![control(
        json!({"op": "style", "turn": 1, "version": 1, "around": {"containers": told}}),
    )];
    let go = tree(&first[0]);
    let path = heard(go, "on", "onClick").expect("a way");
    for _ in 0..2 {
        let press = sent("onClick", find(go, "on"), path.clone(), 1, &json!({}));
        requests.push(press);
    }
    let seen = run(ui, &requests);
    let known = |at: usize| css(&seen[at])["containers"].clone();
    assert_eq!(known(0), json!({}));
    assert_eq!(known(1), told);
    assert_ne!(id(&seen[2], "a"), id(&first[0], "a"));
    assert_eq!(known(2), json!({id(&seen[2], "a"): [200.5, 30.0]}));
    assert_eq!(known(3), json!({}));
}

#[test]
fn what_the_pointer_is_over_survives_a_new_field_before_it() {
    let source = r#"
import { useState } from "liquid:app";
import "./look.css";
export default function View() {
  const [more, setMore] = useState(false);
  return <main><input type="date" />{more && <p>new</p>}<b>b</b><button onClick={() => setMore(true)}>go</button><input type="range" /></main>;
}
"#;
    let look = "button:hover { color: blue } b { color: red } ::-webkit-slider-thumb:hover { opacity: 0.5 }";
    let render = |handler: u64, value: Value| json!({"op": "render", "view": 1, "method": "dispatch", "args": [handler, value]});
    let seen = exchange_values(&[
        load(
            "app.ts",
            &[("app.ts", BARE), ("ui.tsx", source), ("look.css", look)],
        ),
        json!({"op": "open_view", "view": 1}),
        render(
            0,
            json!({"op": "style", "turn": 1, "version": 1, "around": {"hover": [0, 1, 4]}}),
        ),
        render(1, Value::Null),
    ]);
    for (answer, at) in [(&seen[2], 2), (&seen[3], 3)] {
        let value = &answer["value"];
        let button = &value["children"][0]["children"][at];
        assert_eq!(button["type"], "button", "{seen:?}");
        let style = &value["css"]["styles"][button["s"].as_u64().unwrap() as usize];
        assert_eq!(style["color"], "#0000ffff", "{at}");
    }
    let range = &seen[2]["value"]["children"][0]["children"][3];
    let thumb = &range["children"][1]["children"][0]["children"][0];
    assert_eq!(thumb["type"], "::-webkit-slider-thumb");
    assert!(thumb["id"].is_u64() && thumb["d"].is_u64(), "{thumb}");
}

#[test]
fn a_used_shape_takes_the_look_of_its_place_and_stays_within_the_view() {
    let styled = |ui: &str, look: &str| {
        let files = [("app.ts", BARE), ("ui.tsx", ui), ("look.css", look)];
        let mut seen = exchange_values(&[
            load("app.ts", &files),
            json!({"op": "open_view", "view": 1}),
        ]);
        seen.pop().expect("an answer")
    };
    let drawn = |css: &str, inside: &str| {
        let ui = format!(
            "import \"./look.css\"; export default () => <svg viewBox=\"0 0 9 9\">{inside}</svg>;"
        );
        styled(&ui, css)
    };
    let seen = drawn(
        ".warm { fill: red } symbol path { stroke: blue }",
        r##"<symbol id="mark" viewBox="0 0 2 2"><path id="inner" d="M0 0" onClick={() => {}} /></symbol>
<use href="#mark" className="warm" width="4" />"##,
    );
    let copy = &seen["value"]["children"][0]["children"][1]["children"][0];
    let path = &copy["children"][0];
    let look = &seen["value"]["css"]["styles"][path["s"].as_u64().expect("style") as usize];
    assert_eq!(
        (&copy["type"], &copy["props"]["width"]),
        (&json!("svg"), &json!("4"))
    );
    assert_eq!(
        (look["fill"].as_str(), look["stroke"].as_str()),
        (Some("#ff0000ff"), Some("#0000ffff"))
    );
    assert_eq!(path["props"], json!({"d": "M0 0"}));
    assert_eq!(path["id"], Value::Null);
    for own in ["<use id=\"a\" href=\"#a\" />", "<use href=\"#lost\" />"] {
        assert_eq!(
            drawn("", own)["value"]["children"][0]["children"][0]["children"],
            json!([])
        );
    }
    let twice: String = (1..16)
        .map(|at| {
            let last = at - 1;
            format!("<g id=\"n{at}\"><use href=\"#n{last}\" /><use href=\"#n{last}\" /></g>")
        })
        .collect();
    for (inside, hint) in [
        (
            format!("<g id=\"n0\"><path /></g>{twice}"),
            "<use> elements of the App view draw more",
        ),
        (
            "<use href=\"icons.svg#a\" />".into(),
            "name an element of this App",
        ),
        (
            format!("<feFuncR tableValues=\"{}\" />", "1 ".repeat(33)),
            "at most 32 numbers",
        ),
        ("<feFuncR type=\"matrix\" />".into(), "use identity, linear"),
    ] {
        let problem = drawn("", &inside).to_string();
        assert!(problem.contains(hint), "{problem}");
    }
    for (css, place) in [
        ("div { filter: url(#a) }", "filter: url()"),
        ("div { clip-path: url(#a) }", "clip-path: url()"),
    ] {
        let ui = "import \"./look.css\"; export default () => <div><input /></div>;";
        let problem = styled(ui, css).to_string();
        assert!(problem.contains(place), "{problem}");
    }
}

#[test]
fn a_dialog_gives_the_keyboard_back_to_what_opened_it() {
    let seen = acts(
        LAYERS,
        &[
            ("onClick", "open", json!({})),
            ("onClick", "yes", json!({})),
        ],
    );
    let asks = |at: usize| css(&seen[at])["asks"].as_array().unwrap().clone();
    let id = |name: &str| state(&seen[2], name)["ref"].clone();
    let focus = |at: usize, name: &str| {
        let last = asks(at).last().unwrap().clone();
        assert_eq!(last.as_array().unwrap()[1..], [id(name), json!("focus")]);
    };
    focus(1, "yes");
    focus(2, "open");
}

#[test]
fn a_form_that_left_with_the_click_is_not_sent() {
    for kind in ["submit", "reset"] {
        let ui = r#"import { useState } from "liquid:app";
export default function View() {
  const [open, setOpen] = useState(true);
  const [log, say] = useState("");
  const add = (word) => say((all) => all + word);
  return <main><p id="said">{log}</p>
    {open && <form onSubmit={() => add("sent")} onReset={() => add("reset")}>
      <button id="go" type="KIND" onClick={() => { setOpen(false); add("left "); }}>Go</button>
    </form>}
  </main>;
}"#
        .replace("KIND", kind);
        let said = says(&ui, &[("onClick", "go", json!({}))]);
        assert_eq!(said, ["", "left "], "{kind}");
    }
}

#[test]
fn a_prop_that_is_on_or_off_takes_any_value_as_react_does() {
    let seen = run(
        r#"export default () => <main><p id="a" hidden={0}>a</p><p id="b" hidden="yes">b</p>
  <input id="c" disabled="" /><input id="d" disabled={2} /></main>;"#,
        &[control(json!({"op": "style", "around": {}}))],
    );
    let props = |id| &find(tree(&seen[0]), id)["props"];
    assert!(props("a")["hidden"].is_null());
    assert_eq!(props("b")["hidden"], true);
    assert!(props("c")["disabled"].is_null());
    assert_eq!(props("d")["disabled"], true);
}

#[test]
fn what_stands_in_a_fieldset_that_is_off_is_drawn_as_off() {
    let seen = run(
        r#"export default () => <main><fieldset disabled><legend><button id="a">a</button></legend>
  <div><button id="b">b</button><input id="c" /><select id="d" /><a id="e" href="x">e</a></div></fieldset></main>;"#,
        &[control(json!({"op": "style", "around": {}}))],
    );
    let off =
        ["a", "b", "c", "d", "e"].map(|id| find(tree(&seen[0]), id)["props"]["disabled"] == true);
    assert_eq!(off, [false, true, true, true, false]);
}
