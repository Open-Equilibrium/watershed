use super::live::{control, find, run, shown};
use super::{BARE, exchange_values, load};
use serde_json::{Value, json};

fn view(body: &str) -> String {
    format!(
        r#"import {{ useEffect, useRef, useState }} from "liquid:app";
export default function View() {{
  const [said, say] = useState("");
  const list = useRef(null);
  useEffect(() => {{ {body} }}, []);
  return <main id="top"><ul className="list big" ref={{list}}>
    <li id="a" className="row" data-kind="x-1"><b>1</b></li>
    <li id="b" className="row on" data-kind="y"><i><b title="it's">2</b></i></li>
    <li id="c"><input type="checkbox" defaultChecked /><input type="text" disabled /></li>
  </ul><li id="d" className="row">4</li><canvas id="e" /><p>{{said}}</p></main>;
}}"#
    )
}

fn measured(ids: u64) -> Value {
    let place = |id: u64| {
        let sides = (0..24).map(|at| json!(at * id));
        Value::Array(std::iter::once(json!(id)).chain(sides).collect())
    };
    let boxes: Vec<Value> = (1..=ids).map(place).collect();
    control(json!({"op": "measure", "render": 1, "boxes": boxes}))
}

fn said(body: &str) -> String {
    let seen = run(
        &view(body),
        &[control(json!({"op": "style", "around": {}})), measured(9)],
    );
    shown(seen.last().expect("an answer"))
}

#[test]
fn an_element_finds_the_elements_inside_it_as_a_browser_does() {
    let cases = [
        ("li", "a b c"),
        (".row", "a b"),
        ("li.row.on, #c", "b c"),
        (".list > li", "a b c"),
        ("main .list>.row", "a b"),
        (":scope > .on", "b"),
        (":scope main", ""),
        ("[data-kind]", "a b"),
        ("[data-kind^='x']", "a"),
        ("[data-kind|=x]", "a"),
        ("[class~=\"on\"]", "b"),
        ("li:not(.row)", "c"),
        ("li:not([data-kind=y])", "a c"),
        ("ul", ""),
        ("*", "a  b   c  "),
        ("i > b[title=\"it's\"]", ""),
    ];
    for (selector, expected) in cases {
        let selector = json!(selector);
        let body = format!(
            "say('<' + list.current.querySelectorAll({selector}).map((at) => at.id).join(' ') + '>');"
        );
        let answer = said(&body);
        assert!(
            answer.contains(&format!("<{expected}>")),
            "{selector}: {answer}"
        );
    }
    for selector in ["", "li >"] {
        let body = format!(
            "try {{ list.current.querySelectorAll({}); }} catch (error) {{ say(error.message); }}",
            json!(selector)
        );
        let answer = said(&body);
        assert!(
            answer.contains("finds no elements by"),
            "{selector}: {answer}"
        );
    }
}

fn laid() -> Value {
    control(json!({"op": "measure", "render": 99, "boxes": []}))
}

fn asked(ui: &str, messages: &[Value]) -> String {
    let mut all = vec![control(json!({"op": "style", "around": {}})), laid()];
    all.extend_from_slice(messages);
    let seen = run(ui, &all);
    let told = seen.iter().rev().map(shown).find(|said| said != "same");
    told.expect("an answer")
}

#[test]
fn an_attribute_is_the_same_for_code_and_for_the_stylesheet() {
    let names = [
        "[readonly]",
        "[readOnly]",
        "[contenteditable='true']",
        "[colspan='2']",
        "[colSpan]",
        "[tabindex='0']",
        "[maxlength='5']",
        "[contenteditable='']",
        "[spellcheck='false']",
        "[disabled]",
        "[disabled='']",
        "[checked]",
        "[hidden]",
        "[aria-hidden='false']",
        "[aria-busy='true']",
        "[data-on='true']",
        "[data-n='3']",
        "[class~='x']",
        "[for='q']",
        "[open]",
        "[style]",
        "[title]",
        "[type='text']",
    ];
    let ui = r#"import { useEffect, useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("");
  useEffect(() => say("<" + NAMES.map((name) => document.querySelectorAll(`main ${name}`).map((at) => at.id).join("")).join()), []);
  document.querySelector("main *");
  return <main><input id="a" readOnly type="text" maxLength={5} value="v" /><input id="b" disabled type="checkbox" checked={false} onChange={() => {}} /><i id="c" tabIndex={0} aria-hidden={false} aria-busy data-on data-n={3} />
    <table id="d"><tbody id="e"><tr id="f"><td id="g" colSpan={2} style={{ color: "red" }} className="w x" title="">t</td></tr></tbody></table>
    <label id="h" htmlFor="q" hidden={false}>l</label><details id="i" open><summary id="j">s</summary></details><details id="k"><summary id="l">s</summary></details><u id="m" hidden contentEditable suppressContentEditableWarning spellCheck={false}>u</u><p>{said}</p></main>;
}"#
        .replace("NAMES", &json!(names).to_string());
    let answer = asked(&ui, &[]);

    let of_code = answer[answer.rfind('<').expect("the names") + 1..].split(',');
    for (name, by_code) in names.iter().zip(of_code) {
        let ui = format!("import \"./ui.css\";\n{ui}");
        let sheet = format!("main {name} {{ margin-top: 7px; }}");
        let seen = exchange_values(&[
            load(
                "app.ts",
                &[("app.ts", BARE), ("ui.tsx", &ui), ("ui.css", &sheet)],
            ),
            json!({"op": "open_view", "view": 1}),
            control(json!({"op": "style", "around": {}})),
        ]);
        let value = &seen[2]["value"];
        let styled = |id: &char| {
            let place = find(value, &id.to_string())["s"].as_u64();
            value["css"]["styles"][place.unwrap_or(0) as usize]["margin-top"] == 7.0
        };
        let by_sheet: String = ('a'..='m').filter(styled).collect();
        assert_eq!(by_code, by_sheet, "{name}");
    }
}

#[test]
fn a_long_selector_on_a_deep_tree_looks_at_each_ancestor_a_few_times() {
    let sdk = crate::transform::sdk_for(&Default::default()).replace("export ", "");
    let code = format!(
        r#"(() => {{ {sdk}
        {{ let looks = 0;
        const under = (host) => ({{ host, props: {{}}, get type() {{ if (++looks > 5000) throw new Error("too many"); return "div"; }} }});
        let at = null;
        for (let deep = 0; deep < 200; deep++) at = under(at);
        return String(meets(at, selectorOf("i div div div div div div div div div div div"), null)); }}
        }})()"#
    );
    let runtime = rquickjs::Runtime::new().expect("a runtime");
    let context = rquickjs::Context::full(&runtime).expect("a context");
    let answer = context.with(|held| held.eval::<String, _>(code));
    assert_eq!(answer.ok().as_deref(), Some("false"));
}

#[test]
fn a_choice_of_a_disabled_group_is_disabled() {
    let ui = r#"import { useEffect, useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("");
  useEffect(() => say("<" + [...document.querySelectorAll("option:disabled")].map((at) => at.id).join() + ">"), []);
  document.querySelector("option");
  return <main><select><optgroup disabled label="d"><option id="e">e</option></optgroup></select><p>{said}</p></main>;
}"#;
    let answer = asked(ui, &[]);
    assert!(answer.contains("<e>"), "{answer}");
}

#[test]
fn elements_code_may_measure_are_every_text_area_and_no_more_than_there_is_room_for() {
    let followed = |ui: &str| {
        let seen = run(ui, &[laid()]);
        let mut trees = seen
            .iter()
            .rev()
            .map(|answer| match &answer["value"]["tree"] {
                Value::Null => answer["value"].to_string(),
                tree => tree.to_string(),
            });
        let tree = trees.find(|tree| tree.contains("\"main\""));
        tree.expect("a tree").matches("\"ref\":").count()
    };
    let area = "export default () => <main><textarea onBlur={() => {}} /></main>;";
    assert_eq!(followed(area), 1);
    let full = r#"import { useEffect, useRef } from "liquid:app";
const Held = () => <b ref={useRef(null)} />;
export default function View() {
  useEffect(() => { document.querySelector(".row"); }, []);
  return <main>{Array.from({ length: 400 }, (_, at) => <i key={at} className="row" />)}{Array.from({ length: 300 }, (_, at) => <Held key={at} />)}</main>;
}"#;
    assert_eq!(followed(full), 500);
}
