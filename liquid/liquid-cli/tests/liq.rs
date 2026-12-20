#![allow(clippy::unwrap_used)]

use liquid_bridge::harness::Host;
use liquid_channel::{
    COMMANDS, MAX_IMPORT_FILES, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, TOPICS, off_path,
    socket_path_in, topic_reference,
};
use liquid_core::{AgentProfileId, Created, FieldKind, Mutation, Place, Template};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::{fs::PermissionsExt, net::UnixListener};
use std::{fs, path::PathBuf, process::Command};

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new() -> Self {
        let tid = std::thread::current().id();
        let path = PathBuf::from(format!("/tmp/liq-{}-{tid:?}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn liq(&self, args: &str) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_liq"));
        cmd.current_dir(&self.0)
            .env("HOME", &self.0)
            .env_remove("T3CODE_THREAD_ID")
            .args(args.split_ascii_whitespace());
        cmd
    }

    fn call(&self, args: &str, input: &str, ok: bool) -> Value {
        let mut cmd = self.liq(args);
        if !input.is_empty() {
            let path = self.0.join("stdin");
            fs::write(&path, input).unwrap();
            cmd.stdin(fs::File::open(path).unwrap());
        }
        let out = cmd.env("T3CODE_THREAD_ID", "thread").output().unwrap();
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.success(), ok, "{args}: {value}");
        assert_eq!(value["ok"], ok);
        value[if ok { "result" } else { "error" }].clone()
    }
}

#[test]
fn refusals_and_limits() -> std::io::Result<()> {
    let home = Home::new();
    let err = |args: &str| home.call(args, "", false);
    let link = liquid_channel::liq_link_in(&home.0);
    assert_eq!(
        link,
        home.0.join("Library/Application Support/Liquid/bin/liq")
    );
    for target in ["old", env!("CARGO_BIN_EXE_liq"), env!("CARGO_BIN_EXE_liq")] {
        liquid_channel::point_liq_link(&link, std::path::Path::new(target)).unwrap();
    }
    let output = Command::new(&link)
        .env_remove("T3CODE_THREAD_ID")
        .args(["help", "--agent"])
        .output()?;
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    fs::remove_file(&link)?;
    fs::create_dir(&link)?;
    assert!(liquid_channel::point_liq_link(&link, &home.0).is_err());
    assert!(link.is_dir());
    let topics = TOPICS
        .iter()
        .map(|t| topic_reference(t).unwrap())
        .collect::<String>();
    for cmd in COMMANDS {
        assert!(help.contains(cmd.usage) && topics.contains(cmd.usage));
    }
    assert!(help.contains(&liquid_channel::app_limits_table()));
    let failure: Value = serde_json::from_slice(&home.liq("status").output()?.stdout)?;
    assert_eq!(failure["error"]["code"], "no_thread");
    assert_eq!(err("status")["code"], "not_running");
    for cmd in [
        "help",
        "help unknown",
        "status now",
        "row rm T id id",
        "row rm T id --set x=1",
        "history --limit x",
        "app run A add --args []",
        "bad",
    ] {
        assert_eq!(err(cmd)["code"], "usage", "{cmd}");
    }
    let socket = socket_path_in(&home.0);
    let dir = socket.parent().unwrap();
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o000))?;
    assert_eq!(err("status")["code"], "permission_denied");
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    fs::write(off_path(&socket), "offline")?;
    assert_eq!(err("status")["error"], "offline");
    fs::write(home.0.join("big.ts"), vec![b'x'; MAX_REQUEST_BYTES + 1])?;
    let big = err("app draft write A app.ts --file big.ts");
    assert_eq!(big["code"], "too_large");
    assert_eq!(big["limit"], MAX_REQUEST_BYTES);
    let escaped = "\n".repeat(MAX_REQUEST_BYTES / 2);
    assert_eq!(
        home.call("code set C", &escaped, false)["code"],
        "too_large"
    );
    fs::write(home.0.join("x.md"), "# x")?;
    let files = " x.md".repeat(MAX_IMPORT_FILES + 1);
    let many = err(&format!("page import{files}"));
    assert_eq!(many["command"], "page import");
    assert_eq!(many["limit"], MAX_IMPORT_FILES);
    assert!(many["error"].as_str().unwrap().contains("MAX_IMPORT_FILES"));
    let pipe = home.0.join("pipe.md");
    assert!(Command::new("mkfifo").arg(pipe).status()?.success());
    for path in ["pipe.md", "."] {
        assert_eq!(err(&format!("page import {path}"))["code"], "usage");
    }
    Ok(())
}

#[test]
fn oversized_answers_are_never_accepted() {
    let home = Home::new();
    let path = socket_path_in(&home.0);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(path).unwrap();
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        BufReader::new(&stream)
            .read_line(&mut String::new())
            .unwrap();
        let _ = writeln!(stream, "{{\"ok\":true}}{}", " ".repeat(MAX_RESPONSE_BYTES));
    });
    let error = home.call("status", "", false);
    peer.join().unwrap();
    assert_eq!(error["code"], "too_large");
    assert_eq!(error["limit"], MAX_RESPONSE_BYTES);
}

#[test]
fn granted_mutations_are_attributed_reviewable_and_revocable() {
    let home = Home::new();
    let host = Host::open(&home.0, &home.0.join("replica")).unwrap();
    let socket = socket_path_in(&home.0);
    for (path, mode) in [(socket.as_path(), 0o600), (socket.parent().unwrap(), 0o700)] {
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, mode);
    }
    let create = |mutation| host.apply(mutation).unwrap().created.unwrap();
    let ok = |args: &str| home.call(args, "", true);
    let err = |args: &str| home.call(args, "", false);
    let area = create(Mutation::CreateArea {
        id: None,
        name: "Private".into(),
    });
    let Created::Area(area) = area else { panic!() };
    let table = create(Mutation::CreateTable {
        id: None,
        area,
        name: "T".into(),
    });
    let Created::Table(block) = table else {
        panic!()
    };
    create(Mutation::AddField {
        block,
        place: Place::Last,
        name: "Cost".into(),
        kind: FieldKind::Number,
    });
    let thread = "thread".to_owned();
    host.remember(&thread, "scribe");
    assert_eq!(err("row add T")["code"], "no_grant");
    host.apply(Mutation::AllowAgentGrant {
        thread: thread.clone(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    })
    .unwrap();
    assert_eq!(ok("status")["agent"], "scribe");
    let table = ok("table read T");
    assert!(
        table["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["name"] == "Cost" && f["kind"] == "number")
    );
    for cost in [12, 40] {
        ok(&format!("row add T --set Cost={cost}"));
    }
    assert_eq!(
        ok("table rows T --where Cost=12")["rows"][0]["cells"]["Cost"],
        12.0
    );
    let first = ok("table rows T --limit 1");
    assert_eq!(first["cursor"], "1");
    let row = first["rows"][0]["id"].as_str().unwrap();
    let next = ok("table rows T --limit 1 --cursor 1");
    assert_ne!(next["rows"][0]["id"], row);
    assert!(next["cursor"].is_null());
    assert_eq!(err("table rows T --limit 0")["code"], "usage");
    let history = ok("history --mine --limit 5");
    assert_eq!(history[0]["origin"], "cli");
    assert!(
        history[0]["actor"]
            .as_str()
            .unwrap()
            .starts_with("scribe for ")
    );
    let removed = ok(&format!("row rm T {row}"));
    assert!(removed["proposal"].is_string());
    assert_eq!(ok("proposals")[0]["id"], removed["proposal"]);

    let budget = ok("page new Budget");
    let page = budget["page"].as_str().unwrap();
    fs::create_dir(home.0.join("trip")).unwrap();
    fs::write(home.0.join("trip/Trip.md"), "# Trip\n\n![pic](pic.png)\n").unwrap();
    fs::write(home.0.join("trip/pic.png"), b"\x89PNG123").unwrap();
    assert!(ok("page import trip --under Budget")["page"].is_string());
    ok("page new Budget --under Budget");
    assert!(
        err("page read Budget")["error"]
            .as_str()
            .unwrap()
            .contains(page)
    );

    create(Mutation::CreateCapabilities { id: None });
    let skill = create(Mutation::NewSkill {
        id: None,
        name: "budget".into(),
        description: "Checks a budget.".into(),
    });
    let Created::Page(skill) = skill else {
        panic!()
    };
    let code = create(Mutation::AddSkillFile {
        skill,
        path: "test.py".into(),
        page: None,
        code: None,
    });
    let Created::Code(code) = code else { panic!() };
    let changed = home.call(&format!("code set {code}"), "print(2)\n", true);
    assert!(changed["action"].is_string());
    assert_eq!(
        ok(&format!("code read liquid://code/{code}"))["text"],
        "print(2)\n"
    );

    ok(&format!("app new {page} List"));
    let limit = err(&format!("app draft summary List {}", "x".repeat(201)));
    assert_eq!(limit["limit"], 200);
    assert_eq!(limit["command"], "app draft summary");
    let app = ok("app read List");
    fs::write(home.0.join("bad.ts"), "const x = ;").unwrap();
    ok("app draft write List app.ts --file bad.ts");
    assert_eq!(ok("app check List")["built"], false);
    let source = app["files"]["app.ts"].as_str().unwrap();
    home.call("app draft write List app.ts", &format!("{source}\n"), true);
    let built = ok("app check List");
    let ui = built["ui"].as_str().unwrap();
    let button = ui
        .lines()
        .find(|line| line.contains("Button"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let pressed = ok(&format!("app press List {button}"));
    assert!(pressed["ui"].as_str().unwrap().contains("Table 1 rows"));
    ok("app check List --done");
    assert!(ok(r#"app run List add --args {"name":"Walk"}"#)["action"].is_string());
    host.apply(Mutation::RevokeAgentGrant { thread }).unwrap();
    assert_eq!(err("row add T")["code"], "no_grant");
    assert_eq!(err("page import trip/Trip.md")["code"], "no_grant");
    drop(host);
    assert!(!socket.exists());
}
