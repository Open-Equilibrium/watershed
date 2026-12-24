use super::live::{control, css, run, shown};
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
