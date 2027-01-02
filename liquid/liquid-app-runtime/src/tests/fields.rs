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
fn clearing_a_controlled_quantity_clears_zero_too() {
    let ui = r#"import {useState} from "liquid:app";
export default function View() {
  const [amount, setAmount] = useState("");
  const [said, say] = useState("");
  return <form onSubmit={e=>say("sent:"+new FormData(e.currentTarget).get("amount"))}>
    <input id="amount" type="number" name="amount" value={amount} onInput={e=>setAmount(e.target.value)}/>
    <button id="clear" type="button" onClick={()=>setAmount("")}>Clear</button>
    <button id="save">Save</button>
    <p id="said">{said}</p>
  </form>;
}"#;
    for value in ["5", "0"] {
        let seen = says(
            ui,
            &[
                ("onInput", "amount", json!({"value":value})),
                ("onClick", "save", json!({})),
                ("onClick", "clear", json!({})),
                ("onClick", "save", json!({})),
            ],
        );
        assert_eq!(seen[2], format!("sent:{value}"));
        assert_eq!(seen[4], "sent:");
    }
}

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
    let presses: Vec<Value> = (0..40)
        .map(|at| press(["a", "b", "c"][at % 3], version))
        .collect();
    let seen = run(ui, &presses);
    let said = &find(tree(seen.last().expect("an answer")), "said")["children"][0];
    assert_eq!(said, "pressed a", "forty presses ahead of the answers");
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
fn a_late_save_does_not_clear_the_next_entry() {
    let ui = r#"import {useState,useRef} from "liquid:app";
export default function View() {
  const end = useRef(null);
  const [said, say] = useState("");
  return <main>
    <form action={async data=>{
      await new Promise(done=>{end.current=done});
      say("saved:"+data.get("item"));
    }}>
      <input id="item" name="item"/>
      <button id="save">Save</button>
    </form>
    <button id="finish" onClick={()=>end.current()}>Finish</button>
    <p id="said">{said}</p>
  </main>;
}"#;
    for next in ["", "Bread", "Milk"] {
        let mut steps = vec![
            ("onInput", "item", json!({"value":"Milk"})),
            ("onClick", "save", json!({})),
        ];
        if next == "Milk" {
            steps.push(("onInput", "item", json!({"value":""})));
        }
        if !next.is_empty() {
            steps.push(("onInput", "item", json!({"value":next})));
        }
        steps.push(("onClick", "finish", json!({})));
        let seen = acts(ui, &steps);
        if !next.is_empty() {
            assert_eq!(state(&seen[seen.len() - 2], "item")["value"], next);
        }
        let last = seen.last().unwrap();
        assert_eq!(
            shown(&json!({"value":find(tree(last),"said")})),
            "saved:Milk"
        );
        assert_eq!(state(last, "item")["value"], next);
    }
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
