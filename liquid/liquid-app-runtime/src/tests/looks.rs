use super::live::{dispatch, run, shown};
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
