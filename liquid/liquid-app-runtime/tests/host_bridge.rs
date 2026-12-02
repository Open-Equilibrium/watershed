mod common;

use common::{answer, call, error_of, exchange, files, load, refusal};
use liquid_app_runtime::{MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL, MAX_WRITES_PER_CALL};
use serde_json::{Value, json};

const APP: &str = "import { app, query, action, table, text, checkbox } from \"liquid:app\";\n\
const habits = table(\"Habits\", { name: text(), done: checkbox() });\n\
export default app({\n\
  tables: { habits },\n\
  queries: {\n\
    open: query((db) => db.table(habits).list({ filter: { done: false }, sort: { field: \"name\" }, limit: 10 }).map((row) => row.fields.name)),\n\
    guarded: query((db) => { try { db.table(\"Tasks\").list(); } catch (error) { return \"caught\"; } return \"read\"; }),\n\
    everything: query((db) => { db.table(habits).list({ limit: 500 }); db.table(habits).list({ limit: 500 }); return 1; }),\n\
    bytes: query((db) => { db.table(habits).get(\"a\"); db.table(habits).get(\"b\"); return 1; }),\n\
  },\n\
  actions: {\n\
    fill: action({ description: \"Add many habits\", args: {} }, (db) => { for (let i = 0; i < 501; i++) db.table(habits).insert({ name: \"x\" }); }),\n\
  },\n\
});\n";

fn app() -> std::collections::BTreeMap<String, String> {
    files(&[("app.ts", APP)])
}

#[test]
fn a_query_reads_rows_only_through_a_host_answer_and_the_load_declares_the_app() {
    let responses = exchange(&[
        load("app.ts", &app()),
        call("queries.open", json!([])),
        answer(json!({"rows": [{"id": "r1", "fields": {"name": "Run", "done": false}}]})),
    ]);
    assert_eq!(responses[0]["declaration"]["tables"][0]["name"], "Habits");
    assert_eq!(
        responses[0]["declaration"]["tables"][0]["fields"][1],
        json!({"name": "done", "kind": "checkbox"})
    );
    assert_eq!(responses[1]["status"], "ask");
    assert_eq!(
        responses[1]["request"],
        json!({"op": "list", "table": "Habits", "filter": {"done": false}, "sort": {"field": "name"}, "limit": 10})
    );
    assert_eq!(responses[2], json!({"status": "value", "value": ["Run"]}));
}

#[test]
fn a_host_refusal_fails_the_call_even_when_the_app_catches_it() {
    let responses = exchange(&[
        load("app.ts", &app()),
        call("queries.guarded", json!([])),
        refusal("run", "the App is not connected to Tasks"),
    ]);
    assert_eq!(
        error_of(&responses[2]),
        ("run", "the App is not connected to Tasks")
    );
}

#[test]
fn reads_stop_at_the_row_limit_and_name_it() {
    let rows: Vec<Value> = (0..3_000)
        .map(|index| json!({"id": format!("r{index}"), "fields": {}}))
        .collect();
    let responses = exchange(&[
        load("app.ts", &app()),
        call("queries.everything", json!([])),
        answer(json!({"rows": rows})),
        answer(json!({"rows": rows})),
    ]);
    let (kind, message) = error_of(&responses[3]);
    assert_eq!(kind, "limit");
    assert!(
        message.contains(&MAX_READ_ROWS_PER_CALL.to_string()),
        "{message}"
    );
}

#[test]
fn reads_stop_at_the_byte_limit_and_name_it() {
    let large = "x".repeat(3 * 1024 * 1024);
    let responses = exchange(&[
        load("app.ts", &app()),
        call("queries.bytes", json!([])),
        answer(json!({"rows": [{"id": "a", "fields": {"name": large}}]})),
        answer(json!({"rows": [{"id": "b", "fields": {"name": large}}]})),
    ]);
    let (kind, message) = error_of(&responses[3]);
    assert_eq!(kind, "limit");
    assert!(
        message.contains(&MAX_READ_BYTES_PER_CALL.to_string()),
        "{message}"
    );
}

#[test]
fn writes_stop_at_the_write_limit_before_the_next_write_is_sent() {
    let mut requests = vec![load("app.ts", &app()), call("actions.fill", json!([]))];
    requests.extend((0..MAX_WRITES_PER_CALL).map(|_| answer(json!({"id": "r"}))));
    let responses = exchange(&requests);
    assert_eq!(responses.len(), 1 + MAX_WRITES_PER_CALL + 1);
    assert!(
        responses[1..1 + MAX_WRITES_PER_CALL]
            .iter()
            .all(|response| response["status"] == "ask")
    );
    let (kind, message) = error_of(responses.last().expect("a last response"));
    assert_eq!(kind, "limit");
    assert!(
        message.contains(&MAX_WRITES_PER_CALL.to_string()),
        "{message}"
    );
}

#[test]
fn reads_after_the_row_limit_is_crossed_never_reach_the_host() {
    let spree = APP.replace(
        "bytes: query",
        "spree: query((db) => { for (let i = 0; i < 3; i++) { try { db.table(habits).list({ limit: 500 }); } catch (error) {} } return 1; }), bytes: query",
    );
    let rows: Vec<Value> = (0..3_000)
        .map(|index| json!({"id": format!("r{index}"), "fields": {}}))
        .collect();
    let responses = exchange(&[
        load("app.ts", &files(&[("app.ts", &spree)])),
        call("queries.spree", json!([])),
        answer(json!({"rows": rows})),
        answer(json!({"rows": rows})),
    ]);
    assert_eq!(responses.len(), 4, "{responses:?}");
    let (kind, _) = error_of(&responses[3]);
    assert_eq!(kind, "limit", "{responses:?}");
}
