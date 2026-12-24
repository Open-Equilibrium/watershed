use super::live::{control, css, find, run, shown};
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
}

#[test]
fn elements_are_found_from_the_document_and_upwards_and_have_their_place() {
    let answer = said(
        r#"const at = document.querySelector("b[title]");
    say([at.closest(".row").id, at.closest("main").id, at.closest(".none"), at.matches("i b"), document.querySelector("main > li").id,
      document.querySelectorAll("input:checked").length, document.querySelectorAll("input:disabled").length, document.querySelector(".row").offsetWidth > 0].join());"#,
    );
    assert!(answer.contains("b,top,,true,d,1,1,true"), "{answer}");
}

#[test]
fn a_selector_that_apps_lack_says_what_to_write() {
    for selector in [
        "li:hover",
        "li + li",
        "li:nth-child(2)",
        "",
        "li >",
        "[data-kind",
        "::before",
    ] {
        let body = format!(
            "try {{ list.current.querySelectorAll({}); say('fine'); }} catch (error) {{ say(error.message); }}",
            json!(selector)
        );
        let answer = said(&body);
        assert!(
            answer.contains("finds no elements by"),
            "{selector}: {answer}"
        );
    }
    let answer = said(
        "try { list.current['query' + 'Selector']('li'); } catch (error) { say(error.message); }",
    );
    assert!(answer.contains("writes the call out"), "{answer}");
}

#[test]
fn code_gives_a_shown_canvas_its_size() {
    let body = "const at = document.querySelector('canvas'); at.getContext('2d').fillRect(0, 0, 9, 9);
    at.width = 40; at.height = '20.7'; at.getContext('2d').fillRect(0, 0, 1, 1); say([at.width, at.height].join('x'));";
    let seen = run(
        &view(body),
        &[control(json!({"op": "style", "around": {}})), measured(9)],
    );
    let last = seen.last().expect("an answer");
    let shape = last["value"].to_string();
    assert!(
        shape.contains(r#""height":20"#) && shape.contains(r#""width":40"#),
        "{shape}"
    );
    let draws = css(last)["draws"].to_string();
    assert!(draws.contains("40,20"), "{draws}");
    assert!(shown(last).contains("40x20"));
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
fn a_long_selector_on_a_deep_tree_looks_at_each_ancestor_a_few_times() {
    let sdk = crate::transform::sdk_for(&Default::default()).replace("export ", "");
    let code = format!(
        r#"(() => {{ {sdk}
        {{ let looks = 0;
        const under = (host) => ({{ host, props: {{}}, get type() {{ if (++looks > 100000) throw new Error("too many"); return "div"; }} }});
        let at = null;
        for (let deep = 0; deep < 200; deep++) at = under(at);
        const met = ["i div div div div div div div div div div div", "i > div div > div div > div div > div div > div div > div", "div > div div div div > div div div div div > div"]
            .map((text) => meets(at, selectorOf(text), null));
        return [met.join(), looks < 5000].join(); }}
        }})()"#
    );
    let runtime = rquickjs::Runtime::new().expect("a runtime");
    let context = rquickjs::Context::full(&runtime).expect("a context");
    let answer = context.with(|held| held.eval::<String, _>(code));
    assert_eq!(answer.ok().as_deref(), Some("false,false,true,true"));
}

#[test]
fn a_choice_is_checked_and_disabled_as_its_list_says() {
    let ui = r#"import { useEffect, useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("");
  useEffect(() => say([":checked", "option:disabled", "option:enabled", "optgroup:disabled", "optgroup:enabled"].map((name) =>
    [...document.querySelectorAll("option, optgroup")].filter((at) => at.matches(name)).map((at) => at.id).join("")).join()), []);
  document.querySelector("option");
  return <main><input list="all" /><datalist id="all"><option id="a" value="x" /></datalist>
    <select defaultValue="c"><option id="b" disabled>b</option><option id="c">c</option><optgroup id="d" disabled label="d"><option id="e">e</option></optgroup><optgroup id="f" label="f"><option id="g">g</option></optgroup></select><p>{said}</p></main>;
}"#;
    let answer = asked(ui, &[]);
    assert!(answer.ends_with("c,be,acg,d,f"), "{answer}");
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

fn followed(ui: &str, messages: &[Value]) -> (String, usize) {
    let mut all = vec![control(json!({"op": "style", "around": {}})), laid()];
    all.extend_from_slice(messages);
    let seen = run(ui, &all);
    let tree = seen
        .iter()
        .rev()
        .map(|answer| match &answer["value"]["tree"] {
            Value::Null => answer["value"].to_string(),
            tree => tree.to_string(),
        })
        .find(|tree| tree.contains("\"main\""));
    let count = tree.expect("a tree").matches("\"ref\":").count();
    (shown(seen.last().expect("an answer")), count)
}

#[test]
fn elements_code_may_measure_take_only_the_room_that_refs_leave() {
    let ui = r#"import { useEffect, useRef, useState } from "liquid:app";
const Held = () => <b ref={useRef(null)} />;
const closest = (all) => all[0];
export default function View() {
  const [more, set] = useState(ROWS);
  useEffect(() => { FIRST; }, []);
  return <main onClick={() => set(0)}>{Array.from({ length: 400 }, (_, at) => <i key={at} className="row" />)}{Array.from({ length: more }, (_, at) => <Held key={at} />)}</main>;
}"#;
    let with = |rows: &str, first: &str| ui.replace("ROWS", rows).replace("FIRST", first);
    let sought = r#"document.querySelector(".row")"#;
    assert_eq!(followed(&with("300", sought), &[]).1, 500);
    assert_eq!(followed(&with("500", sought), &[]).1, 500);
    let later = format!("{sought}; set(300)");
    assert_eq!(followed(&with("20", &later), &[]).1, 500);
    assert_eq!(followed(&with("20", "closest([1])"), &[]).1, 20);
    let swapped = "set(400)";
    assert_eq!(followed(&with("300", swapped), &[]).1, 400);
}

#[test]
fn every_text_area_is_measured() {
    for on in ["onChange", "onInput", "onKeyDown", "onBlur"] {
        let ui = format!("export default () => <main><textarea {on}={{() => {{}}}} /></main>;");
        assert_eq!(followed(&ui, &[]).1, 1, "{on}");
    }
}

#[test]
fn a_size_set_by_code_ends_when_the_view_writes_another() {
    let ui = r#"import { useEffect, useRef, useState } from "liquid:app";
export default function View() {
  const at = useRef(null);
  const [wide, set] = useState(100);
  const [said, say] = useState("");
  useEffect(() => {
    if (wide === 100 && !said) { at.current.width = 40; set(60); }
    if (wide === 60) { say(`${at.current.width}`); set(100); }
    if (wide === 100 && said) say((all) => all.includes("/") ? all : `${all}/${at.current.width}`);
  }, [wide, said]);
  return <main><canvas ref={at} width={wide} /><p>{said}</p></main>;
}"#;
    assert_eq!(asked(ui, &[laid(), laid(), laid()]), "60/100");
}
