#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, Allows, BlockId, Changed, Created, Error, Grant, Mutation, PageId, Sensitive, Target,
    Template,
};
use serde_json::{Value, json};

struct Session {
    w: Workspace,
    actor: Actor,
    page: PageId,
    app: BlockId,
}

impl Session {
    fn new() -> Self {
        let (mut w, _, page) = app_workspace();
        let actor = scribe(&mut w, Template::CanManage);
        let (made, _) = w
            .cli(
                actor.clone(),
                "app new",
                json!({"page":"Habits","name":"Habits"}),
            )
            .unwrap();
        let app = BlockId::parse(made["app"].as_str().unwrap()).unwrap();
        assert_eq!(made["ref"], format!("liquid://page/{page}/{app}"));
        Self {
            w,
            actor,
            page,
            app,
        }
    }
    fn run(&mut self, command: &str, mut args: Value) -> Result<Value, Failure> {
        args["app"] = json!("Habits");
        self.w
            .cli(self.actor.clone(), command, args)
            .map(|(v, _)| v)
    }
    fn write(&mut self, path: &str, text: &str) -> Result<Value, Failure> {
        self.run("app draft write", json!({"path":path,"text":text}))
    }
    fn button(&mut self) -> Value {
        let check = self.run("app check", json!({})).unwrap();
        assert_eq!(check["errors"], json!([]));
        let button = check["ui"]
            .as_str()
            .unwrap()
            .lines()
            .find(|line| line.contains("Button"))
            .unwrap();
        json!({"element":button.split_whitespace().next().unwrap()})
    }
}

#[test]
fn failed_checks_cannot_be_recorded_or_resumed_after_revocation() {
    let mut s = Session::new();
    s.write("app.ts",r#"import {action, app} from "liquid:app";
        export default app({queries:{},actions:{fail:action({description:"Fail",args:{}},()=>{throw new Error("boom")})}});"#).unwrap();
    s.write("ui.tsx",r#"import {Button, useAction} from "liquid:app";
        export default function UI(){const fail=useAction("fail");return <Button label="Fail" onPress={()=>fail({})}/>;}"#).unwrap();
    let button = s.button();
    let pressed = s.run("app press", button.clone()).unwrap();
    assert!(pressed["errors"][0].as_str().unwrap().contains("boom"));
    assert_eq!(
        s.run("app check", json!({"done":true})).unwrap_err().code,
        "check_failed"
    );
    let read = s.run("app read", json!({})).unwrap();
    assert!(read["draft"]["check"].is_null());
    assert_eq!(read["ref"], format!("liquid://page/{}/{}", s.page, s.app));
    apply(
        &mut s.w,
        Mutation::RevokeAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
        },
    )
    .unwrap();
    allow_grant(&mut s.w, "t", Template::CanManage, None, None);
    assert_eq!(s.run("app press", button).unwrap_err().code, "no_check");
}

#[test]
fn an_app_an_agent_adds_or_drafts_is_marked_on_its_page() {
    let mut s = Session::new();
    let latest = |s: &mut Session, pages: &[PageId]| {
        let newest = s.w.to_review().unwrap().remove(0);
        let mut shown = newest.pages.clone();
        shown.sort_unstable();
        assert_eq!(shown, pages);
        for page in pages {
            let marks = s.w.review_marks(page).unwrap();
            assert_eq!(marks.blocks, [(s.app.clone(), newest.action.clone())]);
        }
        newest.action
    };
    let mut pages = vec![s.page.clone()];
    let added = latest(&mut s, &pages);
    s.write("notes.ts", "export const x = 1;").unwrap();
    let drafted = latest(&mut s, &pages);
    assert_ne!(drafted, added);
    let told = s.w.changes_to_review(&s.page.clone()).unwrap().remove(0);
    let line = |line: &liquid_core::ChangeLine| (line.title.clone(), line.actions.clone());
    let made = vec![added.clone(), drafted.clone()];
    let lines: Vec<_> = told.lines.iter().map(line).collect();
    assert_eq!(lines, [("Created an App".to_owned(), made)]);

    let area = s.w.areas().unwrap()[0].id.clone();
    let today = page(&mut s.w, &area, "Today");
    let view = Mutation::AddAppView {
        page: today.clone(),
        after: None,
        app: s.app.clone(),
        title: "Habits".into(),
    };
    apply(&mut s.w, view).unwrap();
    pages.push(today);
    pages.sort_unstable();
    assert_eq!(latest(&mut s, &pages), drafted);
    s.w.keep(&owner(), &[added, drafted]).unwrap();
    assert!(s.w.to_review().unwrap().is_empty());
    assert!(s.w.review_marks(&s.page).unwrap().blocks.is_empty());
}

#[test]
fn a_page_an_agent_made_takes_in_its_app_and_the_drafts_of_it() {
    let mut s = Session::new();
    let area = s.w.areas().unwrap()[0].id.to_string();
    let run = |s: &mut Session, command: &str, args: Value| {
        s.w.cli(s.actor.clone(), command, args).unwrap().0
    };
    let made = run(&mut s, "page new", json!({"area": area, "title": "Trips"}));
    let page = PageId::parse(made["page"].as_str().unwrap()).unwrap();
    let new = json!({"page": page.to_string(), "name": "Import"});
    run(&mut s, "app new", new);
    let draft = json!({"app": "Import", "path": "notes.ts", "text": "export const x = 1;"});
    run(&mut s, "app draft write", draft);
    let told = s.w.changes_to_review(&page).unwrap();
    let told = told.iter().flat_map(|thread| &thread.lines);
    let told: Vec<_> = told.map(|line| line.actions.clone()).collect();
    let made = s.w.history(None, 3).unwrap().into_iter().rev();
    let made: Vec<_> = made.map(|action| action.id).collect();
    assert_eq!(told, [made]);
}

#[test]
fn a_refused_draft_connection_leaves_running_checks_alone() {
    let mut s = Session::new();
    s.write("app.ts",r#"import {action, app, connection} from "liquid:app";
        export default app({connections:{tasks:connection()},queries:{},actions:{hello:action({description:"Say hi",args:{}},()=>"hi")}});"#).unwrap();
    s.write("ui.tsx",r#"import {Button, useAction} from "liquid:app";
        export default function UI(){const hello=useAction("hello");return <Button label="Hello" onPress={()=>hello({})}/>;}"#).unwrap();
    let button = s.button();
    let area = s.w.areas().unwrap()[0].id.clone();
    let notes = page(&mut s.w, &area, "Notes");
    let save = Mutation::DuplicatePage {
        page: notes,
        template: true,
        with: Default::default(),
        id: None,
    };
    let Created::Page(template) = created(&mut s.w, save) else {
        panic!("a template")
    };
    let (own, _) = table(&mut s.w, &template, "Own");
    let bind = Mutation::SetAppDraftConnection {
        page: s.page.clone(),
        block: s.app.clone(),
        alias: "tasks".into(),
        table: own,
    };
    assert_eq!(apply(&mut s.w, bind).unwrap_err(), Error::NotAllowed);
    s.run("app press", button).unwrap();
}

#[test]
fn draft_edits_need_propose_or_apply_on_the_area_or_page() {
    let mut s = Session::new();
    let area = Target::Area(s.w.areas().unwrap()[0].id.clone());
    let app = Target::App {
        app: s.app.clone(),
        actions: None,
    };
    let edit = Allows {
        apply: true,
        ..Allows::default()
    };
    for (target, allows, outcome) in [
        (area.clone(), READ, None),
        (app, edit, None),
        (area.clone(), SUGGEST, Some("proposal")),
        (Target::Page(s.page.clone()), edit, Some("action")),
    ] {
        let grants = vec![
            Grant {
                target: area.clone(),
                allows: READ,
            },
            Grant { target, allows },
        ];
        let role = role(&mut s.w, grants, Sensitive::ALL.into());
        set_agent_role(&mut s.w, role);
        let result = s.write("notes.ts", "export const x = 1;");
        match outcome {
            Some(key) => assert!(result.unwrap().get(key).is_some()),
            None => assert_eq!(result.unwrap_err().code, "app"),
        }
    }
}

#[test]
fn draft_reads_connected_rows_in_a_fork_and_warns_of_data_loss() {
    let mut s = Session::new();
    let items = table_id(&mut s.w, "Items");
    row(&mut s.w, &items);
    let workouts = table(&mut s.w, &s.page, "Workouts").0;
    for _ in 0..2 {
        row(&mut s.w, &workouts);
    }
    s.write("app.ts",r#"import {app,connection,query} from "liquid:app";
        export default app({connections:{workouts:connection()},queries:{count:query(db=>db.table("workouts").list().length)},actions:{}});"#).unwrap();
    s.write("ui.tsx",r#"import {Text,useQuery} from "liquid:app";
        export default function UI(){return <Text>{String(useQuery("count",{}))+" sessions"}</Text>;}"#).unwrap();
    s.run(
        "app draft connect",
        json!({"alias":"workouts","table":"Workouts"}),
    )
    .unwrap();
    let read = s.run("app read", json!({})).unwrap();
    assert_eq!(
        read["draft"]["connections"],
        json!([{"alias":"workouts","table":"Workouts"}])
    );
    let check = s.run("app check", json!({})).unwrap();
    assert_eq!(check["errors"], json!([]), "{check}");
    assert!(
        check["ui"].as_str().unwrap().contains("2 sessions"),
        "{check}"
    );
    assert!(s.w.app(&s.page, &s.app).unwrap().connections.is_empty());
    assert_eq!(
        s.w.app_drops(&s.page, &s.app, None).unwrap(),
        ["the Table Items with its rows"]
    );
}

#[test]
fn checking_a_draft_refreshes_its_view_without_writing_to_the_live_table() {
    let mut s = Session::new();
    let state = |s: &mut Session| s.run("apps", json!({})).unwrap()[0]["draft"].clone();
    assert_eq!(state(&mut s), "none");
    s.write("notes.ts", "export const note = 1;").unwrap();
    s.run("app draft summary", json!({"summary":"Add notes"}))
        .unwrap();
    assert_eq!(state(&mut s), "unchecked");
    let button = s.button();
    let pressed = s.run("app press", button).unwrap();
    assert_eq!(pressed["actions"], 1);
    assert!(
        pressed["ui"].as_str().unwrap().contains("Table 1 rows"),
        "{pressed}"
    );
    s.run("app check", json!({"done":true})).unwrap();
    assert_eq!(state(&mut s), "checked");
    let items = table_id(&mut s.w, "Items");
    assert_eq!(s.w.rows(&items, &all()).unwrap().count, 0);
    s.run("app draft rm", json!({"path":"notes.ts"})).unwrap();
    assert_eq!(state(&mut s), "unchecked");
    let read = s.run("app read", json!({})).unwrap();
    assert_eq!(read["draft"]["summary"], "Add notes");
    assert!(read["draft"]["files"].get("notes.ts").is_none());
    apply(
        &mut s.w,
        Mutation::DiscardAppDraft {
            page: s.page.clone(),
            block: s.app.clone(),
        },
    )
    .unwrap();
    assert_eq!(state(&mut s), "none");
    let add = json!({"app":"Habits","action":"add","args":{"name":"Walk"}});
    let (result, changed) = s.w.cli(s.actor.clone(), "app run", add).unwrap();
    assert!(result["action"].is_string());
    assert!(changed.contains(&Changed::Reviews));
    assert_eq!(s.w.rows(&items, &all()).unwrap().count, 1);
}

#[test]
fn narrowing_a_grant_ends_the_check_even_if_access_is_later_restored() {
    let mut s = Session::new();
    let button = s.button();
    for role in [Template::CanView, Template::CanManage] {
        allow_grant(&mut s.w, "t", role, None, None);
        let refused = s.run("app press", button.clone()).unwrap_err();
        assert_eq!(refused.code, "no_check");
    }
}
