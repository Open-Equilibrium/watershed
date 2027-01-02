use crate::common;

use std::time::{Duration, Instant};

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, Allows, BlockId, Mutation, PageId, ReadAsset, RoleSetup, Sensitive,
    Step, Target, Template, Trigger,
};
use serde_json::{Value, json};

fn no_assets() -> ReadAsset {
    Box::new(|_| Err(liquid_core::Error::NotFound))
}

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
            .find_map(|line| line.split_once("onClick "))
            .unwrap()
            .1;
        json!({"element":button.trim_end_matches(')')})
    }
}

#[test]
fn failed_checks_cannot_be_recorded_or_resumed_after_revocation() {
    let mut s = Session::new();
    s.write("app.ts",r#"import {action, app} from "liquid:app";
        export default app({queries:{},actions:{fail:action({description:"Fail",args:{}},()=>{throw new Error("boom")})}});"#).unwrap();
    s.write("ui.tsx",r#"import {useAction} from "liquid:app";
        export default function UI(){const fail=useAction("fail");return <button onClick={()=>fail({})}>Fail</button>;}"#).unwrap();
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
fn a_check_ends_when_a_role_or_a_protection_changes() {
    let mut s = Session::new();
    let items = table_id(&mut s.w, "Items");
    let page = s.page.clone();
    let other = role(&mut s.w, Vec::new(), Vec::new());
    let setup = RoleSetup {
        name: "Narrower".into(),
        grants: Vec::new(),
        sensitive: Vec::new(),
    };
    let roles = Vec::new;
    for change in [
        Mutation::SetRole {
            role: other.clone(),
            setup,
        },
        Mutation::ProtectTable {
            table: items.clone(),
            roles: roles(),
        },
        Mutation::UnprotectTable { table: items },
        Mutation::ProtectPage {
            page: page.clone(),
            roles: roles(),
        },
        Mutation::UnprotectPage { page },
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: Template::CanManage.id(),
        },
        Mutation::RemoveRole { role: other },
    ] {
        let told = format!("{change:?}");
        for step in ["change", "undo", "redo"] {
            let button = s.button();
            match step {
                "undo" => drop(s.w.undo(&owner()).unwrap().unwrap()),
                "redo" => drop(s.w.redo(&owner()).unwrap().unwrap()),
                _ => drop(apply(&mut s.w, change.clone()).unwrap()),
            }
            let pressed = s.run("app press", button).map_err(|refused| refused.code);
            assert_eq!(pressed, Err("no_check".into()), "{step} {told}");
        }
    }
}

#[test]
fn undoing_something_else_leaves_a_check_and_a_picture_alone() {
    let mut s = Session::new();
    let section = new_section(&s.page, "milk");
    apply(&mut s.w, section).unwrap();
    let button = s.button();
    let drawing = s.w.app_render(&s.actor, &s.app.to_string()).unwrap();
    s.w.undo(&owner()).unwrap().unwrap();
    assert!(!drawing.ended()());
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
        let grants = vec![grant(area.clone(), READ), grant(target, allows)];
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
    s.write(
        "app.ts",
        r#"import {app,connection,query} from "liquid:app";
        export default app({connections:{workouts:connection()},queries:{count:query(db=>{
            let n=0;
            while(true) {
                const rows=db.table("workouts").list({start:n,limit:500});
                n+=rows.length;
                if(rows.length<500) {
                    if(![2,450,2000].includes(n))throw Error("unexpected row count "+n);
                    return n;
                }
            }
        })},actions:{}});"#,
    )
    .unwrap();
    s.write(
        "ui.tsx",
        r#"import {useQuery} from "liquid:app";
        export default function UI(){const n=useQuery("count",{}); return <p>{String(n)+" sessions"}{Array.from({length:n},(_,i)=><span key={i}><b/><b/><b/><b/><b/><b/><b/></span>)}</p>;}"#,
    )
    .unwrap();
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
    let growth = check["growth"].to_string();
    assert!(
        growth.contains("450") && growth.contains("3000 nodes"),
        "{growth}"
    );
    s.write("ui.tsx", r#"import {useQuery} from "liquid:app";
        export default () => <div>{Array.from({length:useQuery("count",{})},(_,i)=><p key={i}><b>{i}</b></p>)}</div>;"#).unwrap();
    let later = s.run("app check", json!({})).unwrap();
    let growth = later["growth"].to_string();
    assert!(
        growth.contains("450 rows: opened")
            && growth.contains("2000 rows:")
            && !growth.contains("2000 rows: opened"),
        "{growth}"
    );
    assert_eq!(s.w.rows(&workouts, &all()).unwrap().count, 2);
    assert!(s.w.app(&s.page, &s.app).unwrap().connections.is_empty());
    assert_eq!(
        s.w.app_drops(&s.page, &s.app, None).unwrap().lost,
        ["the Table Items with its rows"]
    );
    let bind = Mutation::SetAppDraftConnection {
        page: s.page.clone(),
        block: s.app.clone(),
        alias: "other".into(),
        table: items,
    };
    assert!(apply(&mut s.w, bind).is_err());
    s.run("app check", json!({"done": true})).unwrap();
    assert_eq!(s.run("apps", json!({})).unwrap()[0]["draft"], "checked");
}

#[test]
fn a_render_serves_the_draft_from_a_copy_until_the_picture_comes() {
    let mut s = Session::new();
    let ui = r#"import { useAction, useQuery } from "liquid:app";
export default () => {
  const add = useAction("add");
  const names = useQuery("names") ?? [];
  return <button onClick={() => add({ name: "New item" })}>Draft words {names}</button>;
};"#;
    s.write("ui.tsx", ui).unwrap();
    let app = s.app.to_string();
    let render = s.w.app_render(&s.actor, &app).unwrap();
    let lines = ["[1,null]", r#"{"picture":"png"}"#, "[1,null]"];
    let mut lines = lines.map(|line| Ok(line.into())).into_iter();
    let mut said = Vec::new();
    let answer = render
        .open(no_assets())
        .unwrap()
        .serve(&mut lines, |kind, text| {
            said.push((kind.to_owned(), text.to_owned()));
            Ok(())
        })
        .unwrap();
    assert_eq!(lines.count(), 1, "nothing after the picture is read");
    assert_eq!(answer.unwrap()["picture"], "png");
    let kinds: Vec<&str> = said.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(kinds[0], "tree", "{said:?}");
    assert!(said[0].1.contains("Draft words") && !said[0].1.contains("New item"));
    assert!(said.last().unwrap().1.contains("New item"), "{said:?}");
    let items = table_id(&mut s.w, "Items");
    assert_eq!(s.w.rows(&items, &all()).unwrap().count, 0);

    let office = area(&mut s.w, "Office");
    allow_grant(&mut s.w, "t", Template::CanManage, Some(office), None);
    let refused = s.w.app_render(&s.actor, &app).err().unwrap();
    assert_eq!(refused.code, "not_found");
}

#[test]
fn an_agent_picks_only_among_the_apps_it_may_read() {
    let mut s = Session::new();
    let office = area(&mut s.w, "Office");
    page(&mut s.w, &office, "Desk");
    allow_grant(&mut s.w, "t", Template::CanManage, Some(office), None);
    let app = s.app.to_string();
    let read = |s: &mut Session, app: &str| {
        let asked = json!({"app": app});
        let read = s.w.cli(s.actor.clone(), "app read", asked);
        read.map(|(read, _)| read["page"].clone())
    };
    let none = read(&mut s, "Nothing").unwrap_err();
    for unseen in [&*app, "Habits"] {
        let refused = read(&mut s, unseen).unwrap_err();
        let told = refused.error.replace(unseen, "Nothing");
        assert_eq!(
            (refused.code, told),
            (none.code.clone(), none.error.clone())
        );
    }
    let own = json!({"page": "Desk", "name": "Habits"});
    let (own, _) = s.w.cli(s.actor.clone(), "app new", own).unwrap();
    assert_eq!(read(&mut s, "Habits").unwrap(), own["page"]);
}

#[test]
fn a_check_reads_free_markup_presses_it_and_reports_css_errors_at_their_line() {
    let mut session = Session::new();
    let ui = r#"import { useState } from "liquid:app";
import "./look.css";
export default () => {
  const [name, setName] = useState("Ada");
  return <main className="page"><h1>Hello <b>{name}</b></h1><p>{name.length} of {9}</p>
    <input aria-label="Name" value={name} onChange={(event) => setName(event.target.value)} />
    <button onClick={() => setName("Bob")}>Reset</button>
    <canvas aria-label="Sky" draw={(c, { width }) => c.fillRect(0, 0, width, 2)} />
  </main>;
};"#;
    session.write("ui.tsx", ui).unwrap();
    session.write("look.css", ".page { color: red }").unwrap();
    let check = session.run("app check", json!({})).unwrap();
    assert_eq!(check["errors"], json!([]));
    let shown = "h1\n  \"Hello \"\n  b\n    \"Ada\"\np\n  \"3 of 9\"\ninput \"Name\" = \"Ada\" (onChange #1)\nbutton (onClick #2)\n  \"Reset\"\ncanvas \"Sky\"";
    assert_eq!(check["ui"], shown);
    let typed = session
        .run("app press", json!({"element": "#1", "value": "Grace"}))
        .unwrap();
    assert!(typed["ui"].as_str().unwrap().contains("Grace"), "{typed}");

    for (list, rule, said) in [
        ("notes", "color: var(--none)", "--none is not defined"),
        ("errors", "font-weight: var(--wide)", "font-weight: 5px"),
    ] {
        let look = format!(
            ".page {{ --wide: 5px }}\n@media (prefers-color-scheme: dark) {{ .page {{ {rule} }} }}"
        );
        session.write("look.css", &look).unwrap();
        let check = session.run("app check", json!({})).unwrap();
        let line = check[list][0].as_str().unwrap_or_default();
        assert!(
            line.contains("look.css:2:") && line.contains(said),
            "{check}"
        );
    }
}

#[test]
fn a_check_counts_filters_where_a_pointer_can_be_and_not_everywhere_at_once() {
    let mut session = Session::new();
    let ui = r#"import "./look.css";
export default () => <main>{Array.from({ length: 90 }, (_, at) =>
  <section key={at}><button className={"key k" + at % 10}>{at}</button></section>)}</main>;"#;
    session.write("ui.tsx", ui).unwrap();
    let mut errors = |css: &str| {
        session.write("look.css", css).unwrap();
        session.run("app check", json!({})).unwrap()["errors"].clone()
    };
    assert_eq!(
        errors(".key:hover, section:active { filter: blur(2px) }"),
        json!([])
    );
    for css in [
        "main:hover .key { filter: blur(2px) }",
        "main:has(.key:active) section { filter: blur(2px) }",
        "main:has(.k7:hover) .key { filter: blur(2px) }",
        ".key { filter: blur(2px) }",
    ] {
        let found = errors(css);
        let said = found[0].as_str().unwrap_or_default();
        assert!(said.contains("at most 64 can"), "{css}: {found}");
    }
}

fn with_fonts(css: &str, fonts: &[(&str, &[u8])]) -> Value {
    let mut s = Session::new();
    for (name, bytes) in fonts {
        let font = asset(&mut s.w, name, bytes);
        let args = json!({"app": "Habits", "path": name});
        s.w.write_asset(&s.actor, &args, font).unwrap();
    }
    s.write("styles.css", css).unwrap();
    let ui = r#"import "./styles.css"; export default function UI(){return <p>Hello</p>}"#;
    s.write("ui.tsx", ui).unwrap();
    s.run("app check", json!({})).unwrap()
}

#[test]
fn a_broken_font_is_refused_and_the_check_names_the_line_of_a_feature_it_drops() {
    let ahem = include_bytes!("../../app/test/css_conformance/Ahem.ttf");
    let mut coloured = ahem.to_vec();
    let gasp = coloured.windows(4).position(|tag| tag == b"gasp").unwrap();
    coloured[gasp..gasp + 4].copy_from_slice(b"COLR");
    let css = "@font-face { font-family: A; src: url(good.ttf) }\n\
        @font-face { font-family: C; src: url(old.eot), url(colour.ttf) }\n\
        p { font-family: A }";
    let check = with_fonts(css, &[("good.ttf", ahem), ("colour.ttf", &coloured)]);
    assert_eq!(check["errors"], json!([]));
    let runtime = Session::new().w.app_runtime().unwrap();
    let refused = runtime.inspect("bad.woff2", b"wOF2 but nothing else");
    let refused = Failure::from(refused.unwrap_err()).error;
    assert!(
        refused.starts_with("bad.woff2: it unpacks to more than"),
        "{refused}"
    );
    let [note] = check["notes"].as_array().unwrap().as_slice() else {
        panic!("{check}");
    };
    assert!(
        note.as_str().unwrap().starts_with("styles.css:2:"),
        "{note}"
    );
    assert!(note.as_str().unwrap().contains("colours are not drawn"));
}

#[test]
fn the_check_names_links_that_open_nothing() {
    let mut s = Session::new();
    let links = |rest: &str| {
        format!(
            "export default () => <main><a href=\"#end\">down</a>{rest}<p id=\"end\">x</p></main>;"
        )
    };
    s.write("ui.tsx", &links("")).unwrap();
    let near = s.run("app check", json!({})).unwrap();
    assert!(near["growth"].as_str().unwrap().contains("Skipped"));
    assert_eq!((&near["errors"], &near["notes"]), (&json!([]), &json!([])));
    s.write(
        "ui.tsx",
        &links("<a href=\"https://example.com/a\">web</a>"),
    )
    .unwrap();
    let far = s.run("app check", json!({})).unwrap();
    assert_eq!(far["errors"], json!([]), "{far}");
    assert_eq!(far["notes"], json!([]));
    let shown = far["ui"].as_str().unwrap();
    assert!(shown.contains("a -> https://example.com/a"), "{shown}");
    let long = format!("https://a.com/{}", "x".repeat(2048));
    for dead in [
        "mailto:a@b.c",
        "/a",
        "file:///a",
        "https://",
        "https://a.com:99999",
        &long,
    ] {
        s.write("ui.tsx", &links(&format!("<a href=\"{dead}\">x</a>")))
            .unwrap();
        let check = s.run("app check", json!({})).unwrap();
        let note = check["notes"][0].as_str().unwrap();
        assert!(note.contains(&dead[..dead.len().min(80)]) && note.contains("open nothing"));
    }
}

#[test]
fn the_check_refuses_more_fonts_than_an_app_may_have() {
    let ahem = include_bytes!("../../app/test/css_conformance/Ahem.ttf");
    let css = "@font-face { font-family: A; src: url(a.ttf) } ".repeat(17);
    let check = with_fonts(&css, &[("a.ttf", ahem)]);
    assert!(
        check["errors"][0].as_str().unwrap().contains("at most 16"),
        "{check}"
    );
}

#[test]
fn a_draft_keeps_its_new_tables_after_a_refused_action_and_a_deletion() {
    let mut s = Session::new();
    s.write(
        "app.ts",
        r#"import {action, app, query, table, text} from "liquid:app";
        const notes = table("Notes", {name: text()});
        export default app({
          tables: {notes},
          queries: {names: query((db) => db.table(notes).list().map((row) => row.fields.name))},
          actions: {
            add: action({description: "Add"}, (db) => { db.table(notes).insert({name: "milk"}); }),
            refuse: action({description: "Refuse"}, () => { throw new Error("not now"); }),
            clear: action({description: "Clear"}, (db) => {
              for (const row of db.table(notes).list()) db.table(notes).remove(row.id);
            }),
          },
        });"#,
    )
    .unwrap();
    s.write(
        "ui.tsx",
        r#"import {useAction, useQuery} from "liquid:app";
        export default function UI() {
          const [add, refuse, clear] = [useAction("add"), useAction("refuse"), useAction("clear")];
          const names = useQuery("names") ?? [];
          return <main>
            <p>{names.length} notes</p>
            <button onClick={() => add()}>Add</button>
            <button onClick={() => refuse().catch(() => {})}>Refuse</button>
            <button onClick={() => clear()}>Clear</button>
          </main>;
        }"#,
    )
    .unwrap();
    s.button();
    let mut press = |element: &str| {
        let pressed = s.run("app press", json!({"element": element})).unwrap();
        (pressed["ui"].to_string(), pressed["errors"].to_string())
    };
    assert!(press("#1").0.contains("1 notes"));
    let (ui, errors) = press("#2");
    assert!(
        ui.contains("1 notes") && errors.contains("not now"),
        "{errors}"
    );
    let (ui, errors) = press("#1");
    assert!(ui.contains("2 notes"), "{ui} {errors}");
    let (ui, errors) = press("#3");
    assert!(ui.contains("0 notes"), "{ui} {errors}");
    assert!(!errors.contains("not connected"), "{errors}");
}

const TIDY: &str = r#"
import {action, app, connection, query} from "liquid:app";
const all = (db, name) => db.table(name).list();
export default app({
  connections: {tasks: connection(), log: connection()},
  queries: {left: query((db) => `${all(db, "tasks").length} tasks, ${all(db, "log").length} logged`)},
  actions: {
    add: action({description: "Add"}, (db) => { db.table("tasks").insert({Name: "new"}); }),
    clear: action({description: "Clear"}, (db) => {
      for (const row of all(db, "tasks")) db.table("tasks").remove(row.id);
    }),
  },
});"#;
const TIDY_UI: &str = r#"
import {useAction, useQuery} from "liquid:app";
export default () => {
  const [add, clear] = [useAction("add"), useAction("clear")];
  return <main>
    <p>{useQuery("left")}</p>
    <button onClick={() => add()}>Add</button>
    <button onClick={() => clear()}>Clear</button>
  </main>;
};"#;

#[test]
fn what_a_draft_does_on_its_copy_reaches_no_real_row_automation_or_notification() {
    let mut s = Session::new();
    let tasks = table(&mut s.w, &s.page, "Tasks").0;
    let log = table(&mut s.w, &s.page, "Log").0;
    row(&mut s.w, &tasks);
    let adds = Step::AddRow {
        table: log.clone(),
        cells: Vec::new(),
    };
    let steps = vec![adds, notify("Added")];
    let setup = rule("Log", Trigger::RowAdded(tasks.clone()), steps);
    automate(&mut s.w, setup);
    s.write("app.ts", TIDY).unwrap();
    s.write("ui.tsx", TIDY_UI).unwrap();
    for (alias, table) in [("tasks", "Tasks"), ("log", "Log")] {
        s.run("app draft connect", json!({"alias": alias, "table": table}))
            .unwrap();
    }
    let real = |s: &mut Session| {
        let rows = [&tasks, &log].map(|table| s.w.rows(table, &all()).unwrap().rows);
        let automations = s.w.automations().unwrap();
        let waiting = s.run("proposals", json!({})).unwrap();
        (rows, automations, waiting, entries(&mut s.w).len())
    };
    let before = real(&mut s);

    let mut steps = vec![("app check", json!({}), "1 tasks, 0 logged")];
    steps.push(("app press", json!({"element": "#1"}), "2 tasks, 0 logged"));
    steps.push(("app press", json!({"element": "#2"}), "0 tasks, 0 logged"));
    for (command, mut args, shown) in steps {
        args["app"] = json!(s.app.to_string());
        let (report, changed) = s.w.cli(s.actor.clone(), command, args).unwrap();
        assert!(report["ui"].as_str().unwrap().contains(shown), "{report}");
        assert_eq!(report["errors"], json!([]));
        assert_eq!(report["on"], "the draft's copy, no real data");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(real(&mut s), before);
    }

    let render = s.w.app_render(&s.actor, &s.app.to_string()).unwrap();
    let lines = ["[1,null]", "[2,null]", "{}"].map(|line| Ok(line.into()));
    let mut said: Vec<String> = Vec::new();
    let drawn = render
        .open(no_assets())
        .unwrap()
        .serve(lines.into_iter(), |_, text| {
            said.push(text.to_owned());
            Ok(())
        });
    assert_eq!(
        drawn.unwrap().unwrap()["on"],
        "the draft's copy, no real data"
    );
    let two = said.iter().any(|text| text.contains("2 tasks, 0 logged"));
    let last = said.last().unwrap();
    assert!(two && last.contains("0 tasks, 0 logged"), "{said:?}");
    assert_eq!(real(&mut s), before);

    s.run("app check", json!({"done": true})).unwrap();
    let shown = s.w.app_summary(&s.page, &s.app).unwrap().draft.unwrap();
    let entry = Mutation::ApplyAppDraft {
        page: s.page.clone(),
        block: s.app.clone(),
        draft: shown.content,
        number: 2,
        confirm: true,
    };
    apply(&mut s.w, entry).unwrap();
    let held = s.run("app run", json!({"action": "clear"})).unwrap();
    assert!(held["proposal"].is_string(), "{held}");
}

#[test]
fn what_an_agent_does_to_an_app_is_marked_on_its_pages_and_taken_in_by_a_page_it_made() {
    let mut s = Session::new();
    let area = s.w.areas().unwrap()[0].id.clone();
    s.write("notes.ts", "export const x = 1;").unwrap();
    let today = page(&mut s.w, &area, "Today");
    let view = Mutation::AddAppView {
        page: today.clone(),
        after: None,
        app: s.app.clone(),
        title: "Habits".into(),
    };
    apply(&mut s.w, view).unwrap();
    let pages = s.w.to_review().unwrap().remove(0).pages;
    assert!(pages.len() == 2 && pages.contains(&s.page) && pages.contains(&today));

    let run = |s: &mut Session, command: &str, args: Value| {
        s.w.cli(s.actor.clone(), command, args).unwrap().0
    };
    let new = json!({"area": area.to_string(), "title": "Trips"});
    let made = run(&mut s, "page new", new);
    let page = PageId::parse(made["page"].as_str().unwrap()).unwrap();
    run(
        &mut s,
        "app new",
        json!({"page": page.to_string(), "name": "Import"}),
    );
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
fn a_check_and_a_picture_refuse_an_effect_that_runs_an_action_without_end() {
    let mut s = Session::new();
    let app = r#"import {action, app, query, table, text} from "liquid:app";
const notes = table("Notes", {name: text()});
export default app({
  tables: {notes},
  queries: {count: query((db) => db.table(notes).list().length)},
  actions: {add: action({description: "Add"}, (db) => { db.table(notes).insert({name: "a"}); })},
});"#;
    s.write("app.ts", app).unwrap();
    let ui = r#"import {useAction, useEffect, useQuery} from "liquid:app";
export default function UI() {
  const [add, count] = [useAction("add"), useQuery("count")];
  useEffect(() => { add(); }, [count]);
  return <p>{count}</p>;
}"#;
    s.write("ui.tsx", ui).unwrap();
    let check = s.run("app check", json!({})).unwrap();
    let errors = check["errors"].to_string();
    assert!(errors.contains("runs an action again"), "{check}");
    let render = s.w.app_render(&s.actor, &s.app.to_string()).unwrap();
    let mut said = Vec::new();
    let served = render.open(no_assets()).unwrap();
    let say = |kind: &str, text: &str| {
        said.push((kind.to_owned(), text.to_owned()));
        Ok(())
    };
    let placed = r#"[0,{"op":"style","version":1,"around":{}}]"#;
    let lines = std::iter::once(Ok(placed.to_owned()));
    served.serve(lines, say).unwrap();
    let (kind, text) = said.last().unwrap();
    assert!(kind == "crashed" && text.contains("runs an action again"));
}

#[test]
fn a_check_and_a_press_end_at_the_limit_for_all_their_work() {
    let mut s = Session::new();
    let ui = r#"const slow = () => { for (const end = Date.now() + 200; Date.now() < end;); };
export default function UI() {
  return <button onClick={() => {}}>{Array.from({length: 40}, (_, at) => <canvas key={at} draw={slow} />)}</button>;
}"#;
    s.write("ui.tsx", ui).unwrap();
    let start = |s: &mut Session, command: &str, mut args: Value| {
        args["app"] = json!(s.app.to_string());
        s.w.start_check(&s.actor, command, &args).unwrap().unwrap()
    };
    let (limit, slack) = (Duration::from_secs(1), Duration::from_secs(4));
    for (command, args) in [
        ("app check", json!({})),
        ("app press", json!({"element": "#1"})),
    ] {
        let run = start(&mut s, command, args);
        let began = Instant::now();
        let done = run.run_within(limit);
        assert!(began.elapsed() < limit + slack, "{command}");
        let errors = s.w.end_check(done).unwrap()["errors"].to_string();
        assert!(errors.contains("at most 1 seconds"), "{command}: {errors}");
    }
}

#[test]
fn growth_preserves_sorted_pages_and_listed_rows() {
    let mut s = Session::new();
    let tasks = table(&mut s.w, &s.page, "Tasks").0;
    let rank = field(&mut s.w, &tasks, "rank", liquid_core::FieldKind::Text);
    for value in ["a", "b"] {
        filled_row(
            &mut s.w,
            &tasks,
            &rank,
            liquid_core::Cell::Text(value.into()),
        );
    }
    s.write("app.ts", r#"import {app,connection,query} from "liquid:app";
        export default app({connections:{tasks:connection()},queries:{verify:query((db,{check})=>{
            const table=db.table("tasks");
            const rows=table.list({sort:{field:"rank"},limit:5});
            if(check==="sort" && rows.some((r,i)=>i && rows[i-1].fields.rank>r.fields.rank))throw Error("out of order");
            if(check==="get" && rows.some(r=>table.get(r.id)?.id!==r.id))throw Error("wrong id");
            return rows.length;
        })},actions:{}});"#).unwrap();
    s.run(
        "app draft connect",
        json!({"alias":"tasks","table":"Tasks"}),
    )
    .unwrap();
    let mut results = Vec::new();
    for check in ["sort", "get"] {
        s.write(
            "ui.tsx",
            &format!(
                r#"import {{useQuery}} from "liquid:app";
            export default () => <p>{{useQuery("verify",{{check:"{check}"}})}}</p>;"#
            ),
        )
        .unwrap();
        let report = s.run("app check", json!({})).unwrap();
        assert_eq!(report["errors"], json!([]), "{report}");
        results.push(report["growth"].clone());
    }
    assert_eq!(
        results,
        vec![json!("450 rows: opened; 2000 rows: opened"); 2]
    );
}

#[test]
fn growth_reports_large_pages_without_failing_the_check() {
    let mut s = Session::new();
    let tasks = table(&mut s.w, &s.page, "Tasks").0;
    let field = first_field(&mut s.w, &tasks);
    filled_row(
        &mut s.w,
        &tasks,
        &field,
        liquid_core::Cell::Text("x".repeat(12000)),
    );
    s.write("app.ts", r#"import {app,connection,query} from "liquid:app";
        export default app({connections:{tasks:connection()},queries:{count:query(db=>db.table("tasks").list({limit:500}).length)},actions:{}});"#).unwrap();
    s.write(
        "ui.tsx",
        r#"import {useQuery} from "liquid:app";
        export default () => <p>{useQuery("count",{})}</p>;"#,
    )
    .unwrap();
    s.run(
        "app draft connect",
        json!({"alias":"tasks","table":"Tasks"}),
    )
    .unwrap();
    let report = s.run("app check", json!({})).unwrap();
    assert_eq!(report["errors"], json!([]), "{report}");
    assert!(
        report["growth"].as_str().unwrap().contains("4194304 bytes"),
        "{report}"
    );
    s.run("app check", json!({"done":true})).unwrap();
}

#[test]
fn proposed_check_only_marks_the_draft_that_passed() {
    let mut s = Session::new();
    s.write("notes.ts", "export const x = 1;").unwrap();
    let area = Target::Area(s.w.areas().unwrap()[0].id.clone());
    let role = role(&mut s.w, vec![grant(area, SUGGEST)], Sensitive::ALL.into());
    set_agent_role(&mut s.w, role);
    s.write("notes.ts", "export const x = 2;").unwrap();
    s.run("app check", json!({})).unwrap();
    let reply = s.run("app check", json!({"done":true})).unwrap();
    let waiting =
        s.w.proposals()
            .unwrap()
            .into_iter()
            .find(|p| matches!(p.steps[0].mutation, Mutation::SetAppDraftCheck { .. }))
            .unwrap();
    assert!(
        !waiting
            .description
            .split_whitespace()
            .any(|word| word.len() >= 64)
    );
    apply(
        &mut s.w,
        Mutation::SetAppDraftFile {
            page: s.page.clone(),
            block: s.app.clone(),
            path: "notes.ts".into(),
            text: "export const x = 3;".into(),
        },
    )
    .unwrap();
    assert!(
        s.w.approve(&owner(), &liquid_core::Permission::Owner, &waiting.id)
            .is_err()
    );
    assert!(s.run("app read", json!({})).unwrap()["draft"]["check"].is_null());
    assert_eq!(reply["proposal"], waiting.id.to_string());
    assert!(reply["check"].is_null() && reply["note"].is_string());
    s.run("app check", json!({})).unwrap();
    let again = s.run("app check", json!({"done":true})).unwrap();
    let id = liquid_core::ProposalId::parse(again["proposal"].as_str().unwrap()).unwrap();
    s.w.approve(&owner(), &liquid_core::Permission::Owner, &id)
        .unwrap();
    assert!(s.run("app read", json!({})).unwrap()["draft"]["check"].is_string());
}

#[test]
fn undoing_the_checked_draft_prevents_a_mark() {
    let mut s = Session::new();
    s.write("notes.ts", "export const x = 1;").unwrap();
    let edit = Mutation::SetAppDraftFile {
        page: s.page.clone(),
        block: s.app.clone(),
        path: "notes.ts".into(),
        text: "export const x = 2;".into(),
    };
    apply(&mut s.w, edit).unwrap();
    s.run("app check", json!({})).unwrap();
    s.w.undo(&owner()).unwrap().unwrap();
    assert!(s.run("app check", json!({"done": true})).is_err());
}
