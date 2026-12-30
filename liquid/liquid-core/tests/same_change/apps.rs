use super::*;
use serde_json::{Value, json};

const APP: &str = r#"import { app, connection } from "liquid:app";
export default app({
  tables: {},
  connections: { tasks: connection(), more: connection() },
  queries: {},
  actions: {},
});
"#;

pub fn apps(repeated: &mut Repeated) {
    repeated.with_apps = true;
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, APP);
    let tables = ["Tickets", "Projects"].map(|name| table_in_area(&mut w, &area, name));
    let on = |kind: &str, more: Value| change_of(kind, json!({ "page": page, "block": app }), more);
    let file =
        |path: &str, text: &str| on("SetAppDraftFile", json!({ "path": path, "text": text }));
    let draft = |at: usize| file("app.ts", &format!("{APP}// {at}"));
    let connect = |alias: &str, table: &BlockId| {
        on(
            "SetAppDraftConnection",
            json!({ "alias": alias, "table": table }),
        )
    };
    apply(&mut w, draft(TIMES)).unwrap();
    let turns = vec![
        same("the same file of a draft", draft),
        pair(
            "a file of a draft added and removed",
            || file("more.ts", "export {};"),
            |_| on("RemoveAppDraftFile", json!({ "path": "more.ts" })),
        ),
        same("the same summary of a draft", |at| {
            on(
                "SetAppDraftSummary",
                json!({ "summary": format!("Draft {at}") }),
            )
        }),
        same("the same check of a draft", |at| {
            on(
                "SetAppDraftCheck",
                json!({ "summary": format!("Works {at}") }),
            )
        }),
        same("the same connection of a draft", |at| {
            connect("tasks", &tables[at % 2])
        }),
        same("a draft begun and discarded", |at| match at % 2 {
            0 => on("DiscardAppDraft", json!({})),
            _ => draft(at),
        }),
        pair(
            "a connection of a draft added and removed",
            || connect("more", &tables[0]),
            |_| on("RemoveAppDraftConnection", json!({ "alias": "more" })),
        ),
    ];
    repeated.all(w, turns);
}
