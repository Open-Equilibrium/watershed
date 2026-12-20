#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, Allows, BlockId, Created, Grant, Mutation, PageId, RoleSetup, Sensitive,
    Target, Template,
};
use serde_json::{Value, json};

struct Session {
    w: Workspace,
    actor: Actor,
    page: PageId,
    app: BlockId,
}

fn allow(w: &mut Workspace, role: Template) {
    apply(
        w,
        Mutation::AllowAgentGrant {
            thread: "t".into(),
            profile: AgentProfileId::new("scribe"),
            role: role.id(),
            area: None,
            expires: None,
        },
    )
    .unwrap();
}

impl Session {
    fn new() -> Self {
        let (mut w, _, page) = app_workspace();
        allow(&mut w, Template::CanManage);
        let actor = w
            .agent_actor("t", Some(&AgentProfileId::new("scribe")), &mut vec![])
            .unwrap();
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
    apply(&mut s.w, Mutation::RevokeAgentGrant { thread: "t".into() }).unwrap();
    allow(&mut s.w, Template::CanManage);
    assert_eq!(s.run("app press", button).unwrap_err().code, "no_check");
}

#[test]
fn draft_edits_need_propose_or_apply_on_the_area_or_page() {
    let mut s = Session::new();
    let area = Target::Area(s.w.areas().unwrap()[0].id.clone());
    let app = Target::App {
        app: s.app.clone(),
        actions: None,
    };
    let read = Allows {
        read: true,
        ..Allows::default()
    };
    let edit = Allows {
        apply: true,
        ..Allows::default()
    };
    let suggest = Allows {
        propose: true,
        ..read
    };
    for (target, allows, outcome) in [
        (area.clone(), read, None),
        (app, edit, None),
        (area.clone(), suggest, Some("proposal")),
        (Target::Page(s.page.clone()), edit, Some("action")),
    ] {
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants: vec![
                Grant {
                    target: area.clone(),
                    allows: read,
                },
                Grant { target, allows },
            ],
            sensitive: Sensitive::ALL.into(),
        };
        let Created::Role(role) = created(&mut s.w, Mutation::CreateRole { setup }) else {
            panic!()
        };
        apply(
            &mut s.w,
            Mutation::SetAgentRole {
                agent: AgentProfileId::new("scribe"),
                role,
            },
        )
        .unwrap();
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
    let items =
        s.w.tables()
            .unwrap()
            .into_iter()
            .find(|t| t.name == "Items")
            .unwrap()
            .id;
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
    let items =
        s.w.tables()
            .unwrap()
            .into_iter()
            .find(|t| t.name == "Items")
            .unwrap()
            .id;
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
    let result = s
        .run("app run", json!({"action":"add","args":{"name":"Walk"}}))
        .unwrap();
    assert!(result["action"].is_string());
    assert_eq!(s.w.rows(&items, &all()).unwrap().count, 1);
}

#[test]
fn narrowing_a_grant_ends_the_check_even_if_access_is_later_restored() {
    let mut s = Session::new();
    let button = s.button();
    for role in [Template::CanView, Template::CanManage] {
        allow(&mut s.w, role);
        let refused = s.run("app press", button.clone()).unwrap_err();
        assert_eq!(refused.code, "no_check");
    }
}
