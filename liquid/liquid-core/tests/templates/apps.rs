use super::*;
use liquid_core::{AppCall, Origin, Permission};
use serde_json::json;

const HABITS: &str = r#"import { app, query, action, table, text } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  queries: {
    names: query((db) => db.table(habits).list().map((row) => row.fields.name)),
  },
  actions: {
    add: action({ description: "Add a habit", args: { name: text() } }, (db, args) => { db.table(habits).insert({ name: args.name }); return "added"; }),
  },
});
"#;

fn call() -> AppCall {
    AppCall {
        actor: owner(),
        permission: Permission::Owner,
        origin: Origin::Ui,
    }
}

fn shown(w: &mut Workspace, page: &PageId) -> BlockId {
    let views = w.views(page, 0, usize::MAX).unwrap();
    views[0].block.clone()
}

fn with(app: &BlockId, rows: bool) -> Copied {
    Copied {
        pages: false,
        tables: Vec::new(),
        apps: vec![CopiedPart {
            part: app.clone(),
            rows,
        }],
    }
}

fn save(w: &mut Workspace, page: &PageId, with: Copied) -> PageId {
    let save = DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
        with,
    };
    page_of(created(w, save))
}

#[test]
fn an_app_comes_along_with_tables_of_its_own() {
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let add = |w: &mut Workspace, page: &PageId, app: &BlockId, name: &str| {
        w.run_action(page, app, &call(), "add", json!({"name": name}))
            .unwrap();
    };
    add(&mut w, &page, &app, "Run");
    let choices = w.template_choices(&page).unwrap().parts;
    assert_eq!(
        (choices.len(), choices[0].app, choices[0].rows),
        (1, true, 1)
    );
    let empty = save(&mut w, &page, with(&app, false));
    let filled = save(&mut w, &page, with(&app, true));
    assert_eq!(w.template_choices(&filled).unwrap().parts, []);
    assert_eq!(w.tables().unwrap().len(), 1);
    let names = |w: &mut Workspace, page: &PageId| {
        let app = shown(w, page);
        w.run_query(page, &app, &call(), "names").unwrap().value
    };
    for (template, brought) in [(empty, json!([])), (filled, json!(["Run"]))] {
        let from = CreatePageFrom {
            title: None,
            id: None,
            area: area.clone(),
            parent: None,
            template: template.clone(),
        };
        let made = page_of(created(&mut w, from));
        assert_eq!(names(&mut w, &made), brought);
        let own = shown(&mut w, &made);
        assert_ne!(own, app);
        assert_ne!(own, shown(&mut w, &template));
        add(&mut w, &made, &own, "Walk");
        assert_eq!(names(&mut w, &template), brought);
    }
    assert_eq!(names(&mut w, &page), json!(["Run"]));
}
