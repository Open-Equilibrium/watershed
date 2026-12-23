use super::live::{control, css, find, run, shown};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

const FIELD: &str = r#"import { useRef, useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("new");
  const [held, hold] = useState(null);
  const field = useRef(null);
  const list = ({ target }) => [...target.files].map((file) => [file.name, file.size, file.type, file.lastModified, Object.keys(file).length].join(":")).join("|");
  const tried = (run) => async () => { try { say(`${await run()}`); } catch (error) { say(`${error.name}: ${error.message}`); } };
  return <main>
    <input id="field" ref={field} type="file" name="docs" accept="image/*,.csv" multiple required
      onChange={(event) => { hold(event.target.files[0] ?? null); say(`${event.target.value} ${event.target.files.length} ${list(event)}`); }}
      onCancel={() => say("cancelled")} />
    <label id="label" htmlFor="field">Choose</label>
    <button id="text" onClick={tried(async () => held.text())} />
    <button id="bytes" onClick={tried(async () => [...await held.bytes()])} />
    <button id="both" onClick={tried(async () => (await Promise.all([held.text(), held.arrayBuffer()])).map((got) => got.length ?? got.byteLength))} />
    <button id="code" onClick={tried(() => field.current.click())} />
    <button id="picker" onClick={tried(() => field.current.showPicker())} />
    <button id="preset" onClick={tried(() => { field.current.value = "/etc/passwd"; })} />
    <button id="files" onClick={tried(() => { field.current.files = []; })} />
    <button id="make" onClick={tried(() => new File(["x"], "x.txt"))} />
    <button id="clear" onClick={tried(() => { field.current.value = ""; return `${field.current.value}${field.current.files.length} ${field.current.validationMessage}`; })} />
    <button id="part" onClick={tried(() => held.slice(0, 1))} />
    <button id="form" onClick={() => {}} />
    <p id="said">{said}</p>
  </main>;
}"#;

fn sent(on: &str, target: Value, more: &Value) -> Value {
    let mut message = more.clone();
    message["op"] = json!("event");
    message["sent"] =
        json!({"on": on, "target": target, "version": 1, "seq": 1, "path": [], "then": []});
    control(message)
}

fn tree(seen: &[Value]) -> &Value {
    let trees = seen.iter().rev().map(|answer| {
        let value = &answer["value"];
        match value["type"].as_str() {
            Some("frame") => &value["tree"],
            _ => value,
        }
    });
    trees
        .into_iter()
        .find(|tree| !tree["id"].is_null())
        .expect("a tree")
}

struct Session(&'static str, Vec<Value>);

impl Session {
    fn seen(&self) -> Vec<Value> {
        run(self.0, &self.1)
    }

    fn press(&mut self, id: &str) {
        let seen = run(self.0, &[]);
        let node = find(tree(&seen), id);
        let handler = node["props"]["onClick"]["handler"].as_u64();
        let mut message = sent("onClick", node["id"].clone(), &json!({}));
        if let Some(handler) = handler {
            message["args"][0] = json!(handler);
        }
        self.1.push(message);
    }

    fn choose(&mut self, files: &Value) {
        let field = self.asked("choose")[0][1].clone();
        let given = json!({"field": field, "files": files});
        self.1.push(sent("onFiles", Value::Null, &given));
    }

    fn asked(&self, what: &str) -> Vec<Value> {
        let seen = self.seen();
        let last = seen
            .iter()
            .rev()
            .find_map(|answer| css(answer)["asks"].as_array().cloned())
            .unwrap_or_default();
        last.into_iter().filter(|ask| ask[2] == what).collect()
    }

    fn give(&mut self, read: &Value, data: &str, more: bool) {
        let message = json!({"op": "read", "read": read, "data": data, "more": more});
        self.1.push(control(message));
    }

    fn read(&self) -> Value {
        let seen = self.seen();
        let told = seen.iter().rev().find(|answer| css(answer).is_object());
        css(told.expect("a state"))["read"].clone()
    }

    fn said(&self) -> String {
        let seen = self.seen();
        shown(&json!({"value": find(tree(&seen), "said")}))
    }

    fn shown(&self, id: &str) -> String {
        let seen = self.seen();
        shown(&json!({"value": find(tree(&seen), id)}))
    }
}

fn file(id: u64, name: &str, size: u64) -> Value {
    json!({"id": id, "source": id, "name": name, "size": size, "type": "text/csv", "modified": 5})
}

fn chosen(files: &Value) -> Session {
    let mut session = Session(FIELD, Vec::new());
    session.press("field");
    session.choose(files);
    session
}

#[test]
fn a_press_on_the_field_or_its_label_asks_for_the_dialog_and_code_never_does() {
    for id in ["field", "label"] {
        let mut session = Session(FIELD, Vec::new());
        session.press(id);
        let asks = session.asked("choose");
        assert_eq!(asks.len(), 1, "{id}: {asks:?}");
        assert_eq!(
            asks[0].as_array().expect("an ask")[3..],
            [json!(true), json!("image/*,.csv")]
        );
    }
    for (id, refusal) in [
        ("code", "Error: only a person's press opens a file field"),
        ("picker", "Error: only a person's press opens a file field"),
        ("preset", "Error: only a person chooses the files"),
        ("files", "Error: only a person chooses the files"),
        ("make", "Error: an App makes no files"),
    ] {
        let mut session = Session(FIELD, Vec::new());
        session.press(id);
        assert!(
            session.said().starts_with(refusal),
            "{id}: {}",
            session.said()
        );
        assert_eq!(session.asked("choose"), [] as [Value; 0], "{id}");
    }
}

#[test]
fn the_app_sees_what_a_browser_shows_of_chosen_files_and_nothing_more() {
    let files = json!([file(4, "a.csv", 3), file(5, "b.csv", 9)]);
    let mut session = chosen(&files);
    let said = "C:\\fakepath\\a.csv 2 a.csv:3:text/csv:5:0|b.csv:9:text/csv:5:0";
    assert_eq!(session.said(), said);
    assert_eq!(session.shown("field"), "Choose Files2 files");
    session.press("field");
    session.choose(&files);
    assert_eq!(session.said(), "cancelled");
    session.press("field");
    session.choose(&json!([]));
    assert_eq!(session.shown("field"), "Choose Files2 files");
    session.press("clear");
    assert_eq!(session.said(), "0 Please select one or more files.");
    assert_eq!(session.shown("field"), "Choose FilesNo file chosen");
}

#[test]
fn content_comes_only_when_asked_for_one_file_at_a_time_in_parts() {
    let mut session = chosen(&json!([file(4, "a.csv", 6)]));
    assert_eq!(session.read(), Value::Null);
    session.press("both");
    assert_eq!(session.read(), json!([1, 4, 0]));
    session.give(&json!([1, 4, 0]), "77u/YcO8", true);
    assert_eq!(session.read(), json!([1, 4, 6]));
    session.give(&json!([1, 4, 0]), "AAAA", true);
    assert_eq!(session.read(), json!([1, 4, 6]));
    session.give(&json!([1, 4, 6]), "/w==", false);
    assert_eq!(session.read(), json!([2, 4, 0]));
    session.give(&json!([2, 4, 0]), "AQID", false);
    assert_eq!(session.said(), "3,3");
    assert_eq!(session.read(), Value::Null);
    session.press("bytes");
    session.give(&json!([3, 4, 0]), "AQL/", false);
    assert_eq!(session.said(), "1,2,255");
    session.press("text");
    session
        .1
        .push(control(json!({"op": "read", "read": [4, 4, 0]})));
    assert!(session.said().starts_with("NotReadableError: "));
    session.press("part");
    assert!(
        session
            .said()
            .contains("use text(), bytes() or arrayBuffer()")
    );
}

#[test]
fn a_file_over_the_limit_never_reaches_the_app() {
    let mut session = chosen(&json!([file(4, "a.csv", 6)]));
    session.press("bytes");
    let part = "A".repeat(4 * 512 * 1024);
    let size = part.len() / 4 * 3;
    for turn in 0..=crate::MAX_FILE_BYTES / size {
        session.give(&json!([1, 4, turn * size]), &part, true);
    }
    assert!(session.said().starts_with("NotReadableError: "));
}

#[test]
fn a_whole_file_of_the_largest_size_fits_as_text() {
    let whole = u64::try_from(crate::MAX_FILE_BYTES).expect("a size");
    let mut session = chosen(&json!([file(4, "a.csv", whole)]));
    session.press("both");
    let wide = "8J+YgGFh";
    let size = 1024 * 1024 / 6 * 6;
    let part = wide.repeat(size / 6);
    let parts = crate::MAX_FILE_BYTES / size;
    for turn in 0..parts {
        session.give(&json!([1, 4, turn * size]), &part, true);
    }
    let rest = crate::MAX_FILE_BYTES - parts * size;
    let last = STANDARD.encode("a".repeat(rest));
    session.give(&json!([1, 4, parts * size]), &last, false);
    session.give(&json!([2, 4, 0]), "", false);
    let letters = parts * size / 6 * 4 + rest;
    assert_eq!(session.said(), format!("{letters},0"));
}

const FORM: &str = r#"import { useState } from "liquid:app";
export default function View() {
  const [said, say] = useState("new");
  return <form onSubmit={(event) => {
    const data = new FormData(event.currentTarget);
    say(data.getAll("docs").map((file) => `${file instanceof File} ${file.name}:${file.size}`).join("|"));
  }}>
    <input id="field" type="file" name="docs" />
    <button id="send">Send</button><button id="reset" type="reset">Back</button>
    <p id="said">{said}</p>
  </form>;
}"#;

#[test]
fn a_form_holds_the_files_and_a_reset_forgets_them() {
    let mut session = Session(FORM, Vec::new());
    session.press("send");
    assert_eq!(session.said(), "true :0");
    session.press("field");
    session.choose(&json!([file(4, "a.csv", 6)]));
    assert_eq!(session.shown("field"), "Choose Filea.csv");
    session.press("send");
    assert_eq!(session.said(), "true a.csv:6");
    session.press("reset");
    assert_eq!(session.shown("field"), "Choose FileNo file chosen");
}
