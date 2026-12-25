use crate::common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, Allows, AutomationSetup, BlockId, Changed, Created, Error, Grant, Mutation, PageId,
    ReadAsset, Sensitive, Step, Target, Template, Trigger,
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
    for page in &pages {
        assert!(s.w.review_marks(page).unwrap().blocks.is_empty());
    }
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
    s.write("ui.tsx",r#"import {useAction} from "liquid:app";
        export default function UI(){const hello=useAction("hello");return <button onClick={()=>hello({})}>Hello</button>;}"#).unwrap();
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
    s.write(
        "ui.tsx",
        r#"import {useQuery} from "liquid:app";
        export default function UI(){return <p>{String(useQuery("count",{}))+" sessions"}</p>;}"#,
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
        pressed["ui"].as_str().unwrap().contains("New item"),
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
    assert_eq!(refused.code, "denied");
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

#[test]
fn a_check_tries_a_parent_alone_and_the_largest_of_alike_sections() {
    let mut session = Session::new();
    let mut check = |css: &str, counts: &str| {
        let ui = format!(
            r#"import "./look.css";
export default () => <main>{{{counts}.map((count, key) => <section key={{key}}>
  {{Array.from({{ length: count }}, (_, at) => <i key={{at}}>{{at}}</i>)}}<button>a</button></section>)}}</main>;"#
        );
        session.write("look.css", css).unwrap();
        session.write("ui.tsx", &ui).unwrap();
        session.run("app check", json!({})).unwrap()
    };
    let parent = "section:hover i { filter: blur(2px) } section:has(button:hover) i { filter: none } button:hover { color: red }";
    for (css, counts) in [
        (parent, "[70]"),
        ("section:hover i { filter: blur(2px) }", "[5, 70, 9]"),
    ] {
        let found = check(css, counts);
        let said = found["errors"][0].as_str().unwrap_or_default();
        assert!(said.contains("at most 64 can"), "{css}: {found}");
    }
    let found = check("section:hover i { filter: blur(3px) }", "[60, 5, 9]");
    assert_eq!(found["errors"], json!([]));
    assert!(!found["notes"].to_string().contains("tried the pointer"));
}

#[test]
fn a_check_names_the_pointer_places_it_left_untried_and_only_those() {
    let mut session = Session::new();
    let css = ".key:hover { filter: blur(2px) }";
    session.write("look.css", css).unwrap();
    let mut untried = |kinds: usize| {
        let ui = format!(
            r#"import "./look.css";
export default () => <main>{{Array.from({{ length: 90 }}, (_, at) =>
  <button key={{at}} className={{"key k" + at % {kinds}}}>{{at}}</button>)}}</main>;"#
        );
        session.write("ui.tsx", &ui).unwrap();
        let check = session.run("app check", json!({})).unwrap();
        assert_eq!(check["errors"], json!([]));
        let notes = check["notes"].as_array().unwrap().clone();
        let mut notes = notes.into_iter().filter_map(|note| {
            let note = note.as_str()?.to_owned();
            note.contains("tried the pointer").then_some(note)
        });
        notes.next()
    };
    assert_eq!(untried(32), None);
    let note = untried(33).unwrap();
    assert!(note.contains("32 of 33 kinds"), "{note}");
    assert!(note.contains("more than 64 elements"), "{note}");
    session
        .write(
            "look.css",
            "main:has(.key:hover) .key { filter: blur(2px) }",
        )
        .unwrap();
    let check = session.run("app check", json!({})).unwrap();
    assert!(check["errors"][0].is_string(), "{check}");
    let notes = check["notes"].to_string();
    assert!(notes.contains("tried the pointer on 1 of 33"), "{notes}");
}

#[test]
fn a_check_refuses_what_only_a_hidden_branch_holds_and_notes_what_is_hard_to_read() {
    let mut session = Session::new();
    let ui = r#"import { useState } from "liquid:app";
import "./look.css";
export default () => {
  const [more, setMore] = useState(false);
  return <main><p className="pale">Pale</p><input />
    <button onClick={() => setMore(true)}>More</button>
    {more && <video />}
  </main>;
};"#;
    session.write("ui.tsx", ui).unwrap();
    session
        .write("look.css", ".pale { color: #ccc; background: #fff }")
        .unwrap();
    let button = {
        let check = session.run("app check", json!({})).unwrap();
        let errors = check["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{check}");
        let error = errors[0].as_str().unwrap();
        assert!(error.starts_with("ui.tsx:7:14: <video>"), "{error}");
        let notes = check["notes"].to_string();
        for part in [
            "<input> has no label",
            "in light: “Pale”",
            "in dark: “Pale”",
        ] {
            assert!(notes.contains(part), "{part}: {notes}");
        }
        json!({"element": "#1"})
    };
    let pressed = session.run("app press", button).unwrap();
    assert_eq!(pressed["presses"], 1, "{pressed}");
    let errors = pressed["errors"].as_array().unwrap();
    let videos = errors
        .iter()
        .filter(|error| error.to_string().contains("<video>"));
    assert_eq!(videos.count(), 1, "{errors:?}");
    let done = session.run("app check", json!({"done": true}));
    assert_eq!(done.unwrap_err().code, "check_failed");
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
fn the_check_names_what_is_no_css_and_goes_on() {
    let mut s = Session::new();
    s.write(
        "styles.css",
        ".a { colr: red; color: #0; color: blue !ie }\n.b { *zoom: 1; margin: 10; color: inherit }",
    )
    .unwrap();
    s.write(
        "ui.tsx",
        "import \"./styles.css\";\nexport default () => <p className=\"b\" style={{ width: \"wide\", height: 4 }}>x</p>;",
    )
    .unwrap();
    let check = s.run("app check", json!({})).unwrap();
    assert_eq!(check["errors"], json!([]), "{check}");
    let notes: Vec<&str> = check["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note.as_str().unwrap())
        .collect();
    let wanted = [
        ("styles.css:1:", "did you mean color?"),
        ("styles.css:1:", "#0 is not a colour"),
        ("styles.css:1:", "blue"),
        ("styles.css:2:", "*zoom is not a property"),
        ("styles.css:2:", "10px"),
        ("<p>", "width: wide"),
    ];
    assert_eq!(notes.len(), wanted.len(), "{notes:?}");
    for (note, (place, part)) in notes.iter().zip(wanted) {
        assert!(
            note.starts_with(place) && note.contains(part) && note.contains("left out"),
            "{note}"
        );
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
fn a_check_lays_the_view_out_and_reports_what_fails_in_events_timers_and_effects() {
    let mut session = Session::new();
    let ui = r#"import { useEffect, useInterval, useRef, useState } from "liquid:app";
export default () => {
  const box = useRef(null);
  const [said, say] = useState("new");
  useEffect(() => say(`${box.current.clientWidth} wide`), []);
  useEffect(() => { const id = setTimeout(() => { throw new Error("late"); }, 900); return () => clearTimeout(id); }, []);
  useInterval(() => say("tick"), 2000);
  return <main><p ref={box}>{said}</p>
    <button onClick={() => { say("pressed"); throw new Error("early"); }}>Go</button>
    <input aria-label="Name" onKeyDown={(event) => say(event.key)} />
  </main>;
};"#;
    session.write("ui.tsx", ui).unwrap();
    let check = session.run("app check", json!({})).unwrap();
    let shown = check["ui"].as_str().unwrap().to_owned();
    assert_eq!(
        shown,
        "p\n  \"300 wide\"\nbutton (onClick #2)\n  \"Go\"\ninput \"Name\" (onKeyDown #3)\ntimer #1 every 2000 ms\ntimer #4 after 900 ms"
    );
    let failed = |check: &Value, line: &str| {
        let errors = check["errors"].as_array().unwrap().clone();
        let found = errors
            .iter()
            .filter(|error| error.as_str().unwrap().contains(line));
        assert_eq!(found.count(), 1, "{line}: {errors:?}");
    };
    failed(&check, "ui.tsx:6:");
    let pressed = session.run("app press", json!({"element": "#2"})).unwrap();
    assert!(pressed["ui"].as_str().unwrap().contains("pressed"));
    failed(&pressed, "ui.tsx:9:");
    let key = json!({"element": "#3", "value": "Enter"});
    let typed = session.run("app press", key).unwrap();
    assert!(typed["ui"].as_str().unwrap().contains("Enter"), "{typed}");
}

const COUNTED: &str = r#"
import {action, app, query, table, text} from "liquid:app";
const notes = table("Notes", {name: text()});
export default app({
  tables: {notes},
  queries: {count: query((db) => db.table(notes).list().length)},
  actions: {add: action({description: "Add"}, (db) => { db.table(notes).insert({name: "a"}); })},
});"#;

fn counted(effect: &str) -> Session {
    let mut s = Session::new();
    s.write("app.ts", COUNTED).unwrap();
    let ui = r#"import {useAction, useEffect, useInterval, useQuery} from "liquid:app";
export default function UI() {
  const [add, count] = [useAction("add"), useQuery("count")];
  EFFECT
  return <main><p>{count} notes</p><button onClick={() => add()}>Add</button></main>;
}"#;
    s.write("ui.tsx", &ui.replace("EFFECT", effect)).unwrap();
    s
}

#[test]
fn a_check_tries_timers_on_data_of_their_own() {
    let mut s = counted("useInterval(() => add(), 1000);");
    let press = s.button();
    let pressed = s.run("app press", press).unwrap();
    assert!(pressed["ui"].to_string().contains("1 notes"), "{pressed}");
    assert_eq!(pressed["actions"], 1);
}

#[test]
fn a_check_shows_what_an_effect_wrote_and_refuses_one_that_never_ends() {
    let mut s = counted("useEffect(() => { add(); }, []);");
    let check = s.run("app check", json!({})).unwrap();
    assert!(check["ui"].to_string().contains("1 notes"), "{check}");
    assert_eq!(check["errors"], json!([]));
    let mut s = counted("useEffect(() => { add(); }, [count]);");
    let check = s.run("app check", json!({})).unwrap();
    let errors = check["errors"].to_string();
    assert!(errors.contains("runs an action again"), "{check}");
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
    let setup = AutomationSetup {
        name: "Log".into(),
        trigger: Some(Trigger::RowAdded(tasks.clone())),
        outside: false,
        conditions: Vec::new(),
        steps: vec![
            Step::AddRow {
                table: log.clone(),
                cells: Vec::new(),
            }
            .into(),
            Step::Notify {
                message: "Added".into(),
            }
            .into(),
        ],
    };
    let setup = Box::new(setup);
    apply(&mut s.w, Mutation::CreateAutomation { setup }).unwrap();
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
    let entry = Mutation::ApplyAppDraft {
        page: s.page.clone(),
        block: s.app.clone(),
        number: 2,
        confirm: true,
    };
    apply(&mut s.w, entry).unwrap();
    let held = s.run("app run", json!({"action": "clear"})).unwrap();
    assert!(held["proposal"].is_string(), "{held}");
}
