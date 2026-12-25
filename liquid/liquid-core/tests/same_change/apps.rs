use super::*;
use liquid_core::Mutation as M;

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
    let page = &page;
    let draft = |at: usize| M::SetAppDraftFile {
        page: page.clone(),
        block: app.clone(),
        path: "app.ts".into(),
        text: format!("{APP}// {at}"),
    };
    apply(&mut w, draft(TIMES)).unwrap();
    let turns: Vec<(&str, Turn)> = vec![
        ("the same file of a draft", { Box::new(|at, _| draft(at)) }),
        ("a file of a draft added and removed", {
            Box::new(|at, _| match at % 2 {
                0 => M::SetAppDraftFile {
                    page: page.clone(),
                    block: app.clone(),
                    path: "more.ts".into(),
                    text: "export {};".into(),
                },
                _ => M::RemoveAppDraftFile {
                    page: page.clone(),
                    block: app.clone(),
                    path: "more.ts".into(),
                },
            })
        }),
        ("the same summary of a draft", {
            Box::new(|at, _| M::SetAppDraftSummary {
                page: page.clone(),
                block: app.clone(),
                summary: format!("Draft {at}"),
            })
        }),
        ("the same check of a draft", {
            Box::new(|at, _| M::SetAppDraftCheck {
                page: page.clone(),
                block: app.clone(),
                summary: format!("Works {at}"),
            })
        }),
        ("the same connection of a draft", {
            Box::new(|at, _| M::SetAppDraftConnection {
                page: page.clone(),
                block: app.clone(),
                alias: "tasks".into(),
                table: tables[at % 2].clone(),
            })
        }),
        ("a draft begun and discarded", {
            Box::new(|at, _| match at % 2 {
                0 => M::DiscardAppDraft {
                    page: page.clone(),
                    block: app.clone(),
                },
                _ => draft(at),
            })
        }),
        ("a connection of a draft added and removed", {
            Box::new(|at, _| match at % 2 {
                0 => M::SetAppDraftConnection {
                    page: page.clone(),
                    block: app.clone(),
                    alias: "more".into(),
                    table: tables[0].clone(),
                },
                _ => M::RemoveAppDraftConnection {
                    page: page.clone(),
                    block: app.clone(),
                    alias: "more".into(),
                },
            })
        }),
    ];
    repeated.all(w, turns);
}
