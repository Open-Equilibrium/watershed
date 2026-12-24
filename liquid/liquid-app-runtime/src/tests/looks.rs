use super::live::{css, dispatch, find, run, shown};
use serde_json::{Value, json};

fn view(body: &str, attributes: &str) -> String {
    format!(
        r#"import {{ useEffect, useRef, useState }} from "liquid:app";
export default function View() {{
  const held = useRef(null);
  const [said, say] = useState("");
  const act = (event) => {{ const node = held.current; {body} }};
  return <main><i id="a" ref={{held}} onClick={{act}} {attributes}>a</i><p>{{said}}</p></main>;
}}"#
    )
}

fn click() -> Value {
    dispatch(1, json!({}))
}

fn looks(answer: &Value, name: &str) -> Value {
    let node = find(&answer["value"], "a");
    css(answer)["styles"][node["s"].as_u64().unwrap_or(0) as usize][name].clone()
}

#[test]
fn a_ref_sets_the_style_of_its_element_until_the_view_writes_it_again() {
    let body = r#"node.style.color = "rgb(1, 2, 3)"; node.style.setProperty("margin-top", "7px");
      say([node.style.color, node.style.getPropertyValue("margin-top"), node.style.width].join());"#;
    let seen = run(&view(body, "style={{ width: 9 }}"), &[click()]);
    assert_eq!(shown(&seen[1]), "argb(1, 2, 3),7px,9px");
    assert_eq!(looks(&seen[1], "margin-top"), 7.0);
    assert_eq!(looks(&seen[1], "width"), 9.0);
    let body = r#"if (!said) node.style.color = "rgb(1, 2, 3)"; say(said ? "twice" : "once");"#;
    for (written, seen) in [
        (
            "said === \"twice\" ? \"rgb(4, 5, 6)\" : \"red\"",
            ["#010203ff", "#040506ff"],
        ),
        ("\"red\"", ["#010203ff", "#010203ff"]),
    ] {
        let attributes = format!("style={{{{ color: {written} }}}}");
        let answers = run(&view(body, &attributes), &[click(), click()]);
        assert_eq!(
            [1, 2].map(|at| looks(&answers[at], "color")),
            seen,
            "{written}"
        );
    }
}

#[test]
fn a_style_from_a_ref_is_checked_and_bounded() {
    let many = r#"for (let at = 0; at < 200; at++) node.style.setProperty(`--v${at}`, "1");"#;
    for (body, hint) in [
        (many, "at most 100 properties"),
        ("node.style.cssText = \"color: red\";", "set each property"),
        (
            "node.style.setProperty(\"color\", \"red\", \"important\");",
            "write !important in the stylesheet",
        ),
    ] {
        let seen = run(&view(body, ""), &[click()]);
        let answer = seen[1].to_string();
        assert!(answer.contains(hint), "{body}: {answer}");
    }
}

#[test]
fn a_paste_gives_the_app_its_plain_text_alone() {
    let ui = r#"import { useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("");
  const pasted = (event) => {
    const { clipboardData: held } = event;
    event.preventDefault();
    say([held.getData("text/plain"), held.getData("text/html"), held.files.length, held.items.length, held.types].join("|"));
  };
  return <main><input onPaste={pasted} /><p>{said}</p></main>;
}"#;
    let paste = json!({"value": "", "from": 0, "to": 0, "text": "a b"});
    let seen = run(ui, &[dispatch(1, paste)]);
    assert_eq!(shown(&seen[1]), "a b||0|0|text/plain", "{}", seen[1]);
}
