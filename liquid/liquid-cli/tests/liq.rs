#![recursion_limit = "256"]
#![allow(clippy::unwrap_used)]

use liquid_bridge::harness::{AGENT_HOST, Host};
use liquid_channel::{
    COMMANDS, MAX_IMPORT_FILES, MAX_PICTURE_BYTES, MAX_RENDER_FILE_BYTES, MAX_RENDER_FILES,
    MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, TOPICS, off_path, socket_path_in, topic_reference,
};
use liquid_core::{
    AgentProfileId, Created, FieldKind, Mutation, Place, Repository, SourceKind, Template,
};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::{fs::PermissionsExt, net::UnixListener};
use std::{
    fs,
    process::{Command, Output, Stdio},
};

mod kit;
use kit::{Home, ended};

impl Home {
    fn call(&self, args: &str, input: &str, ok: bool) -> Value {
        let mut cmd = self.liq(args);
        if !input.is_empty() {
            let path = self.0.join("stdin");
            fs::write(&path, input).unwrap();
            cmd.stdin(fs::File::open(path).unwrap());
        }
        let out = bounded(cmd.env("T3CODE_THREAD_ID", "thread"), args);
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.success(), ok, "{args}: {value}");
        assert_eq!(value["ok"], ok);
        value[if ok { "result" } else { "error" }].clone()
    }
}

fn bounded(cmd: &mut Command, args: &str) -> Output {
    ended(cmd.stdout(Stdio::piped()).spawn().unwrap(), args)
}

#[test]
fn an_agent_has_no_command_that_installs_or_signs_in_a_provider() {
    let home = Home::new();
    for args in [
        "provider install codex",
        "provider sign-in codex",
        "provider sign-out codex",
        "install codex",
        "login codex",
        "logout codex",
        "auth login codex",
        "auth connect codex",
    ] {
        let refused = home.call(args, "", false);
        let named = refused["error"].as_str().unwrap();
        assert!(named.starts_with(&format!("no command {args}")), "{named}");
    }
    let setup = [
        "provider", "install", "sign-in", "sign-out", "login", "logout", "auth",
    ];
    for command in COMMANDS {
        let named = command
            .usage
            .split_ascii_whitespace()
            .any(|word| setup.contains(&word));
        assert!(!named, "{}", command.usage);
    }
}

#[test]
fn refusals_and_limits() -> std::io::Result<()> {
    let home = Home::new();
    let err = |args: &str| home.call(args, "", false);
    let link = liquid_channel::liq_link_in(&home.0);
    let support = if cfg!(target_os = "linux") {
        ".local/share/liquid"
    } else {
        "Library/Application Support/Liquid"
    };
    assert_eq!(link, home.0.join(support).join("bin/liq"));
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
    let usage = COMMANDS.iter().find(|cmd| cmd.name == "view rows").unwrap();
    let topic = |name| topic_reference(name).unwrap().contains(usage.usage);
    assert!(topic("tables") && !topic("workspace"));
    assert!(help.contains(&liquid_channel::app_limits_table()));
    let failure: Value = serde_json::from_slice(&home.liq("status").output()?.stdout)?;
    assert_eq!(failure["error"]["code"], "no_thread");
    assert_eq!(err("status")["code"], "not_running");
    for cmd in [
        "help",
        "help unknown",
        "status now",
        "row rm",
        "row rm T id --set x=1",
        "history --limit x",
        "app run A add --args []",
        "bad",
    ] {
        let error = err(cmd);
        assert_eq!(error["code"], "usage", "{cmd}");
        let message = error["error"].as_str().unwrap();
        assert_eq!(message.contains("no command"), cmd == "bad", "{cmd}");
        if cmd.starts_with("help") {
            assert!(message.contains(&TOPICS.join(", ")));
        }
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
    let large = home.call("code set C", &escaped, false);
    assert_eq!(large["code"], "too_large");
    fs::write(home.0.join("x.md"), "# x")?;
    let files = " x.md".repeat(MAX_IMPORT_FILES + 1);
    let many = err(&format!("page import{files}"));
    assert_eq!(many["command"], "page import");
    assert_eq!(many["limit"], MAX_IMPORT_FILES);
    assert!(many["error"].as_str().unwrap().contains("MAX_IMPORT_FILES"));
    fs::write(home.0.join("old.png"), "old")?;
    for target in ["shot.jpg", "none/shot.png"] {
        assert_eq!(err(&format!("app render A {target}"))["code"], "usage");
    }
    for wrong in ["import", "import none.csv", "import .", "export T a.txt"] {
        assert_eq!(err(&format!("table {wrong}"))["code"], "usage", "{wrong}");
    }
    assert_eq!(err("app render A old.png")["code"], "channel_off");
    assert_eq!(fs::read(home.0.join("old.png"))?, b"old");
    let pipe = home.0.join("pipe.md");
    assert!(Command::new("mkfifo").arg(pipe).status()?.success());
    for path in ["pipe.md", "."] {
        assert_eq!(err(&format!("page import {path}"))["code"], "usage");
    }
    Ok(())
}

fn read_json(reader: &mut impl BufRead) -> std::io::Result<Value> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

fn check_record(reader: &mut impl BufRead, header: Value, bytes: &[u8]) -> std::io::Result<()> {
    assert_eq!(read_json(reader)?, header);
    let mut data = vec![0; bytes.len()];
    reader.read_exact(&mut data)?;
    assert_eq!(data, bytes);
    assert_eq!(read_json(reader)?, json!({"kind":"end"}));
    Ok(())
}

#[test]
fn command_payloads_and_import_boundaries() -> std::io::Result<()> {
    let home = Home::new();
    fs::create_dir(home.0.join("trip"))?;
    fs::write(home.0.join("trip/a.md"), "# A")?;
    fs::write(home.0.join("trip/a.png"), "png")?;
    fs::write(home.0.join("trip/a.csv"), "No.\nA-1")?;
    fs::write(home.0.join("outside.png"), "private")?;
    std::os::unix::fs::symlink("../outside.png", home.0.join("trip/link.png"))?;
    let path = socket_path_in(&home.0);
    fs::create_dir_all(path.parent().unwrap())?;
    let listener = UnixListener::bind(path)?;
    let peer = std::thread::spawn(move || -> std::io::Result<()> {
        for _ in 0..=COMMANDS.len() {
            let (mut stream, _) = listener.accept()?;
            let mut reader = BufReader::new(&stream);
            let request = read_json(&mut reader)?;
            if request["command"] == "page import" {
                let from = "trip/a.md";
                let md = json!({"kind":"markdown","path":from,"from":null,"bytes":3});
                check_record(&mut reader, md, b"# A")?;
                let wants = json!({"wants":[
                    {"from":"missing.md","path":"trip/a.png"},
                    {"from":from,"path":"trip/missing.png"},
                    {"from":from,"path":"trip/../outside.png"},
                    {"from":from,"path":"trip/link.png"},
                    {"from":from,"path":"trip/a.png"}
                ]});
                writeln!(&stream, "{wants}")?;
                let image = json!({"kind":"image","path":"trip/a.png","from":from,"bytes":3});
                check_record(&mut reader, image, b"png")?;
            }
            if request["command"] == "table import" {
                let mut text = vec![0; 7];
                reader.read_exact(&mut text)?;
                assert_eq!(text, b"No.\nA-1");
            }
            let mut request = request;
            if request["command"] == "table export" {
                request["text"] = json!("No.\r\n");
            }
            if request["command"] == "app render" {
                request["picture"] = json!("cG5n");
            }
            writeln!(stream, "{}", json!({"ok":true,"result":request}))?;
        }
        let (mut stream, _) = listener.accept()?;
        read_json(&mut BufReader::new(&stream))?;
        let _ = writeln!(stream, "{{\"ok\":true}}{}", " ".repeat(MAX_RESPONSE_BYTES));
        Ok(())
    });
    let cases = json!({
        "status": ["", {}],
        "pages": ["--search budget --under P --limit 3 --cursor 3",
            {"search":"budget","under":"P","limit":3,"cursor":"3"}],
        "page read": ["P", {"page":"P"}],
        "page new": ["Trip --template T", {"title":"Trip","template":"T","under":null}],
        "page import": ["trip --under P", {"under":"P"}],
        "chart read": ["P C", {"page":"P","chart":"C"}],
        "comment list": ["--row R --open --limit 3 --cursor c",
            {"page":null,"row":"R","open":true,"limit":3,"cursor":"c"}],
        "comment add": ["--page P Fixed", {"page":"P","row":null,"text":"Fixed"}],
        "comment reply": ["--comment C Fixed", {"comment":"C","text":"Fixed"}],
        "comment resolve": ["--comment C", {"comment":"C"}],
        "templates": ["", {}],
        "code read": ["C", {"code":"C"}],
        "page edit": ["P --version V", {"page":"P","version":"V","text":"stdin"}],
        "code set": ["C", {"code":"C","text":"stdin"}],
        "tables": ["", {}],
        "sources": ["", {}],
        "table read": ["T", {"table":"T"}],
        "table template": ["T --template P", {"table":"T","template":"P","none":false}],
        "table rows": ["T --field x --field y --where x=1 --search z --sort y:desc --total x:sum --limit 3 --cursor c",
            {"table":"T","field":["x","y"],"where":["x=1"],"search":"z","sort":["y:desc"],"total":["x:sum"],"limit":3,"cursor":"c"}],
        "table import": ["trip/a.csv --into T --same x --map x=y --leave-out z --add-all --day-first",
            {"files":[{"name":"a.csv","bytes":7}],"paths":null,"into":"T","same":"x","under":null,
             "map":["x=y"],"leave-out":["z"],"add-all":true,"day-first":true,"decimal-comma":false,"dry-run":false}],
        "table export": ["T out.csv", {"table":"T","file":null}],
        "table new": ["P Tasks", {"page":"P","name":"Tasks","text":"stdin"}],
        "field add": ["T State --kind select --option Open --option Done --several",
            {"table":"T","name":"State","kind":"select","option":["Open","Done"],"to":null,
             "formula":null,"prefix":null,"several":true}],
        "field set": ["T State --holds one",
            {"table":"T","field":"State","name":null,"kind":null,"holds":"one","formula":null}],
        "field rm": ["T State", {"table":"T","field":"State"}],
        "option add": ["T State Won", {"table":"T","field":"State","name":"Won"}],
        "option set": ["T State Won Gone",
            {"table":"T","field":"State","option":"Won","name":"Gone"}],
        "option rm": ["T State Won", {"table":"T","field":"State","option":"Won"}],
        "view new": ["P T --layout board --group State",
            {"page":"P","table":"T","name":null,"layout":"board","group":"State","date":null,
             "where":[],"sort":[]}],
        "view tab": ["V Mine --where x=1 --sort y",
            {"view":"V","name":"Mine","layout":null,"group":null,"date":null,"where":["x=1"],
             "sort":["y"]}],
        "view set": ["V --tab Mine --clear where",
            {"view":"V","tab":"Mine","name":null,"layout":null,"group":null,"date":null,
             "where":[],"sort":[],"clear":["where"]}],
        "view rows": ["V --tab Board --where x=1 --sort y:desc --limit 3 --cursor c",
            {"view":"V","tab":"Board","where":["x=1"],"sort":["y:desc"],"limit":3,"cursor":"c"}],
        "automation list": ["", {}],
        "automation set": ["--id A", {"id":"A","text":"stdin"}],
        "row add": ["T --set x=1 --set y=2", {"table":"T","set":["x=1","y=2"],"text":null}],
        "row set": ["T R S --set x=1 --add y=2 --add y=3 --remove z=4",
            {"table":"T","rows":["R","S"],"set":["x=1"],"add":["y=2","y=3"],"remove":["z=4"],"text":null}],
        "row rm": ["T R", {"table":"T","rows":["R"]}],
        "row move": ["--row R --row S --to U --map x=y --add z --page n --leave-out s --dry-run",
            {"row":["R","S"],"to":"U","map":["x=y"],"add":["z"],"page":["n"],"leave-out":["s"],
             "without-history":false,"dry-run":true}],
        "proposals": ["--wait P", {"wait":"P"}],
        "routine add": ["News --at 07:30 --on mon,fri",
            {"title":"News","every":null,"at":"07:30","on":"mon,fri","once":null,"text":"stdin"}],
        "routines": ["", {}],
        "history": ["--mine --limit 2", {"mine":true,"limit":2}],
        "apps": ["", {}],
        "app new": ["P List", {"page":"P","name":"List"}],
        "app read": ["A", {"app":"A","save":null}],
        "app draft write": ["A x.ts --file trip/a.md", {"app":"A","path":"x.ts","text":"# A"}],
        "app draft rm": ["A x.ts", {"app":"A","path":"x.ts"}],
        "app draft summary": ["A desc", {"app":"A","summary":"desc"}],
        "app draft connect": ["A cost T", {"app":"A","alias":"cost","table":"T"}],
        "app draft disconnect": ["A cost", {"app":"A","alias":"cost"}],
        "app check": ["A --done", {"app":"A","done":true}],
        "app press": ["A #1 --value v", {"app":"A","element":"#1","value":"v"}],
        "app render": ["A shot.png --width 340 --dark --do click:Add --do key:Tab",
            {"app":"A","width":"340","wait":null,"dark":true,"reduced":false,"do":["click:Add","key:Tab"]}],
        "app run": [r#"A add --args {"n":1}"#, {"app":"A","action":"add","args":{"n":1}}]
    });
    assert_eq!(cases.as_object().unwrap().len(), COMMANDS.len());
    for command in COMMANDS {
        let name = command.name;
        let case = &cases[name];
        let args = format!("{name} {}", case[0].as_str().unwrap());
        let mut expected = json!({"thread":"thread","command":name,"args":case[1]});
        if name == "app render" {
            expected["file"] = json!("shot.png");
        }
        if name == "table export" {
            expected["file"] = json!("out.csv");
        }
        assert_eq!(home.call(&args, "stdin", true), expected);
    }
    assert_eq!(fs::read(home.0.join("shot.png"))?, b"png");
    assert_eq!(fs::read(home.0.join("out.csv"))?, b"No.\r\n");
    assert_eq!(
        home.call("row set T R --set x=1", "", true)["args"],
        json!({"table":"T","rows":["R"],"set":["x=1"],"add":[],"remove":[],"text":null})
    );
    let error = home.call("status", "", false);
    assert_eq!(error["code"], "too_large");
    assert_eq!(error["limit"], MAX_RESPONSE_BYTES);
    peer.join().unwrap()
}

fn device_thread() -> Value {
    json!({"thread": {"device": {"client": "phone", "since_ms": 1}}})
}

impl Home {
    fn meta(&self, script: &str, threads: &Value) {
        self.linked_meta(script, threads, false);
    }

    fn linked_meta(&self, script: &str, threads: &Value, linked: bool) {
        let folder = self.0.join(".meta-harness");
        let meta = folder.join("meta program");
        fs::create_dir_all(&folder).unwrap();
        fs::write(&meta, format!("#!/bin/sh\ntouch ran\n{script}\n")).unwrap();
        fs::set_permissions(&meta, fs::Permissions::from_mode(0o755)).unwrap();
        let kept = json!({"meta": meta, "linked": linked, "threads": threads});
        fs::write(folder.join("device-threads.json"), kept.to_string()).unwrap();
    }

    fn ran(&self) -> bool {
        fs::remove_file(self.0.join("ran")).is_ok()
    }
}

#[test]
fn a_call_of_a_thread_a_device_started_goes_to_that_device() {
    let home = Home::new();
    home.meta(
        r#"[ "$*" = "device-call thread" ] || exit 1
echo '{"state":"open"}'
read -r asked
printf '{"ok":true,"result":%s}\n' "$asked""#,
        &device_thread(),
    );
    let asked = json!({"thread":"thread","command":"page read","args":{"page":"P"}});
    assert_eq!(home.call("page read P", "", true), asked);

    fs::write(home.0.join("a.md"), "# A").unwrap();
    home.meta(
        r#"echo '{"state":"open"}'
read -r asked; read -r record; read -r text
echo '{"wants":[]}'
read -r end
[ "$text$end" = '# A{"kind":"end"}{"kind":"end"}' ] && echo '{"ok":true,"result":"imported"}'"#,
        &device_thread(),
    );
    assert_eq!(home.call("page import a.md", "", true), "imported");
}

#[test]
fn signs_of_life_before_an_answer_do_not_count_as_part_of_it() {
    let home = Home::new();
    let answer = |result: &str| json!({"ok": true, "result": result}).to_string() + "\n";
    let most = "x".repeat(MAX_RESPONSE_BYTES - answer("").len());
    fs::write(home.0.join("answer"), answer(&most)).unwrap();
    home.meta(
        r#"echo '{"state":"open"}'
read -r asked
printf ' '; sleep 0.2; printf '  '
cat answer"#,
        &device_thread(),
    );
    assert_eq!(home.call("status", "", true), most.as_str());

    fs::write(home.0.join("answer"), answer(&format!("{most}x"))).unwrap();
    let error = home.call("status", "", false);
    assert_eq!(error["code"], "too_large");
}

#[test]
fn only_a_thread_that_surely_belongs_here_reaches_the_liquid_of_this_computer() {
    let home = Home::new();
    let socket = socket_path_in(&home.0);
    fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let local = UnixListener::bind(socket).unwrap();
    local.set_nonblocking(true).unwrap();
    let refused = |code: &str| {
        let refused = home.call("row rm T R", "", false);
        assert_eq!(refused["code"], code, "{refused}");
        let heard = local.accept();
        assert!(heard.is_err(), "{code}: the call reached this computer");
        home.ran()
    };
    let endless = format!(
        r#"printf '{{"state":"busy"'; head -c {} /dev/zero | tr '\0' ' '; echo '}}'"#,
        65 * 1024
    );
    let other = json!({"other": {"device": {"client": "phone", "since_ms": 1}}});
    for (script, tied, untied) in [
        (r#"echo '{"state":"away"}'"#, "not_running", "not_running"),
        (r#"echo '{"state":"unreachable"}'"#, "not_running", "failed"),
        (r#"echo '{"state":"refused"}'"#, "no_access", "no_access"),
        (r#"echo '{"state":"busy"}'"#, "busy", "busy"),
        (
            r#"echo '{"state":"failed","error":"No token"}'; exit 1"#,
            "failed",
            "failed",
        ),
        ("echo open", "failed", "failed"),
        ("exit 1", "failed", "failed"),
        (r#"printf '{"state":"not_passed"}'"#, "failed", "failed"),
        (endless.as_str(), "failed", "failed"),
        (
            r#"echo '{"state":"open"}'; read -r asked"#,
            "unanswered",
            "unanswered",
        ),
        (
            r#"echo '{"state":"open"}'; read -r asked; printf '{"ok":true}'"#,
            "unanswered",
            "unanswered",
        ),
        (
            r#"echo '{"state":"open"}'; read -r asked; printf '{"ok":true,"result":"\303'"#,
            "unanswered",
            "unanswered",
        ),
    ] {
        for (threads, code) in [(&device_thread(), tied), (&other, untied)] {
            home.meta(script, threads);
            assert!(refused(code), "{script}: meta was asked");
        }
    }
    home.meta(r#"echo '{"state":"not_passed"}'"#, &device_thread());
    refused("failed");
    for known in ["refused", "something newer"] {
        home.meta("exit 1", &json!({"thread": known}));
        assert!(!refused("no_access"), "{known}: known without meta");
    }
    home.linked_meta(r#"echo '{"state":"refused"}'"#, &json!({}), true);
    assert!(refused("no_access"), "a linked host asks about each thread");
    let file = home.0.join(".meta-harness/device-threads.json");
    for damaged in ["", "{}", "{\"meta\":\"/meta\",\"threads\":{"] {
        fs::write(&file, damaged).unwrap();
        refused("failed");
    }
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    refused("failed");
    fs::remove_dir(&file).unwrap();

    local.set_nonblocking(false).unwrap();
    let peer = std::thread::spawn(move || {
        for _ in 0..5 {
            let (mut stream, _) = local.accept().unwrap();
            read_json(&mut BufReader::new(&stream)).unwrap();
            writeln!(stream, "{{\"ok\":true,\"result\":\"here\"}}").unwrap();
        }
    });
    let here = |asked: bool| {
        assert_eq!(home.call("status", "", true), "here");
        assert_eq!(home.ran(), asked);
    };
    here(false);
    let mut known = other.clone();
    known["thread"] = json!("here");
    for (threads, asked) in [
        (&json!({"else": "here", "arrived": "freed"}), false),
        (&json!({"thread": "freed", "else": "refused"}), false),
        (&known, false),
        (&other, true),
    ] {
        home.meta(r#"echo '{"state":"not_passed"}'"#, threads);
        here(asked);
    }
    peer.join().unwrap();
}

#[test]
fn an_option_without_its_value_takes_no_other_option_for_one() {
    let home = Home::new();
    for (args, option) in [
        ("row move --row R --to U --leave-out --dry-run", "leave-out"),
        ("row move --row R --to --dry-run", "to"),
        ("table rows T --search --limit 3", "search"),
        ("history --limit --mine", "limit"),
    ] {
        let error = home.call(args, "", false);
        assert_eq!(error["code"], "usage", "{args}");
        let told = error["error"].as_str().unwrap();
        assert!(told.contains(&format!("--{option}")), "{told}");
    }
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
        host: AGENT_HOST.into(),
        thread: thread.clone(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    })
    .unwrap();
    assert_eq!(ok("status")["agent"], "scribe");
    let table = ok("table read T");
    let fields = table["fields"].as_array().unwrap();
    assert!(
        fields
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
    let actor = history[0]["actor"].as_str().unwrap();
    assert!(actor.starts_with("scribe for "));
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
    let ambiguous = err("page read Budget");
    assert_eq!(ambiguous["code"], "ambiguous");
    assert!(ambiguous["error"].as_str().unwrap().contains(page));

    host.apply(Mutation::RevokeAgentGrant {
        host: AGENT_HOST.into(),
        thread,
    })
    .unwrap();
    assert_eq!(err("row add T")["code"], "no_grant");
    fs::write(home.0.join("trip.md"), "# Trip").unwrap();
    assert_eq!(err("page import trip.md")["code"], "no_grant");
    drop(host);
    assert!(!socket.exists());
}

#[test]
fn a_picture_of_an_app_goes_in_and_comes_out_as_a_file() {
    let home = Home::new();
    let host = Host::open(&home.0, &home.0.join("replica")).unwrap();
    let ok = |args: &str| home.call(args, "", true);
    let err = |args: &str| home.call(args, "", false);
    let area = Mutation::CreateArea {
        id: None,
        name: "Private".into(),
    };
    host.apply(area).unwrap();
    host.remember("thread", "scribe");
    let allow = |role: Template| {
        host.apply(Mutation::AllowAgentGrant {
            host: AGENT_HOST.into(),
            thread: "thread".into(),
            profile: AgentProfileId::new("scribe"),
            role: role.id(),
            area: None,
            expires: None,
        })
        .unwrap()
    };
    allow(Template::CanEdit);
    ok("page new Trip");
    ok("app new Trip Shop");

    let sizes = [4_u32.to_be_bytes(), 3_u32.to_be_bytes()].concat();
    let head = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &sizes[..]].concat();
    let pixels: Vec<u8> = (0..2_500_000_u32).map(|at| (at % 251) as u8).collect();
    let picture = [head, pixels].concat();
    fs::write(home.0.join("mine.png"), &picture).unwrap();
    ok("app draft write Shop img/hero.png --file mine.png");
    let draft = &ok("app read Shop")["draft"];
    let told = &draft["assets"]["img/hero.png"];
    assert_eq!(told["size"], picture.len());
    assert_eq!(told["dots"], json!([4, 3]));
    assert!(draft["files"].get("img/hero.png").is_none());

    fs::write(home.0.join("back.png"), "old").unwrap();
    let saved = ok("app read Shop --save img/hero.png=back.png");
    assert_eq!(saved["file"], "back.png");
    assert_eq!(saved["size"], picture.len());
    assert!(saved.get("bytes").is_none());
    assert_eq!(fs::read(home.0.join("back.png")).unwrap(), picture);

    fs::write(home.0.join("text.png"), "no picture").unwrap();
    let large = fs::File::create(home.0.join("large.png")).unwrap();
    large.set_len(MAX_PICTURE_BYTES as u64 + 1).unwrap();
    let write = "app draft write Shop a.png";
    for (args, code, said) in [
        (write, "usage", "--file"),
        (
            "app draft write Shop a.png --file none.png",
            "usage",
            "none.png",
        ),
        ("app draft write Shop a.png --file text.png", "app", "a.png"),
        (
            "app draft write Shop a.png --file large.png",
            "limit",
            "MAX_PICTURE_BYTES",
        ),
        (
            "app draft write None a.png --file mine.png",
            "not_found",
            "None",
        ),
        ("app read Shop --save img/hero.png", "usage", "--save"),
        (
            "app read Shop --save ui.tsx=back.png",
            "not_found",
            "picture or font",
        ),
        (
            "app read Shop --save img/hero.png=none/a.png",
            "usage",
            "folder",
        ),
    ] {
        let refused = err(args);
        assert_eq!(refused["code"], code, "{args}: {refused}");
        let error = refused["error"].as_str().unwrap();
        assert!(error.contains(said), "{args}: {error}");
    }
    assert_eq!(fs::read(home.0.join("back.png")).unwrap(), picture);
    let held = ok("app read Shop")["draft"]["assets"].clone();
    assert_eq!(held.as_object().unwrap().len(), 1);

    allow(Template::CanView);
    let denied = err("app draft write Shop a.png --file mine.png");
    let text = err("app draft write Shop a.ts --file text.png");
    assert_eq!(denied, text);
    assert!(
        denied["error"].as_str().unwrap().contains("Role"),
        "{denied}"
    );
    ok("app read Shop --save img/hero.png=seen.png");
    assert_eq!(fs::read(home.0.join("seen.png")).unwrap(), picture);
}

#[test]
fn sources_lists_repository_sources_and_their_view_tabs_and_never_rows() {
    let home = Home::new();
    let host = Host::open(&home.0, &home.0.join("replica")).unwrap();
    let area = host.apply(Mutation::CreateArea {
        id: None,
        name: "Private".into(),
    });
    let Some(Created::Area(area)) = area.unwrap().created else {
        panic!()
    };
    host.apply(Mutation::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: vec![Repository {
            owner: "Open-Equilibrium".into(),
            name: "watershed".into(),
        }],
    })
    .unwrap();
    host.apply(Mutation::AddSource {
        area,
        parent: None,
        name: "bank-export.csv".into(),
        kind: SourceKind::File,
    })
    .unwrap();
    host.remember("thread", "scribe");
    host.apply(Mutation::AllowAgentGrant {
        host: AGENT_HOST.into(),
        thread: "thread".into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    })
    .unwrap();

    let listed = home.call("sources", "", true);
    let [source] = listed.as_array().unwrap().as_slice() else {
        panic!("{listed}")
    };
    assert_eq!(source["name"], "watershed");
    assert_eq!(source["repository"], "Open-Equilibrium/watershed");
    assert_eq!(source.as_object().unwrap().len(), 4);
    let tab = |list: &str, name: &str| {
        let mut tabs = source["tabs"].as_array().unwrap().iter();
        tabs.find(|tab| tab["list"] == list && tab["name"] == name)
            .unwrap()
    };
    let open = tab("pulls", "Open");
    let link = open["link"].as_str().unwrap();
    assert!(link.starts_with("liquid://source/"));
    assert_eq!(
        open["url"],
        "https://github.com/Open-Equilibrium/watershed/pulls?q=is%3Apr+is%3Aopen"
    );
    assert_eq!(open["partly"], false);
    assert_eq!(open.as_object().unwrap().len(), 6);
    assert_eq!(tab("branches", "Without")["partly"], true);
}

#[test]
fn a_render_step_gives_a_plain_file_by_its_name_and_never_its_path() -> std::io::Result<()> {
    let home = Home::new();
    fs::create_dir(home.0.join("in"))?;
    fs::write(home.0.join("in/march.csv"), "a,b")?;
    fs::write(home.0.join("in/april.csv"), "c")?;
    std::os::unix::fs::symlink("march.csv", home.0.join("in/link.csv"))?;
    let pipe = home.0.join("in/pipe.csv");
    assert!(Command::new("mkfifo").arg(pipe).status()?.success());
    let large = fs::File::create(home.0.join("in/large.csv"))?;
    large.set_len(MAX_RENDER_FILE_BYTES + 1)?;
    let path = socket_path_in(&home.0);
    fs::create_dir_all(path.parent().unwrap())?;
    let listener = UnixListener::bind(path)?;

    let render = "app render A a.png --do";
    let many = format!("file:Bill{}", ">in/april.csv".repeat(MAX_RENDER_FILES + 1));
    for (step, code, said) in [
        ("file:Bill>in", "usage", "in is not a plain file"),
        ("file:Bill>in/link.csv", "usage", "is not a plain file"),
        ("file:Bill>in/pipe.csv", "usage", "is not a plain file"),
        ("file:Bill>/dev/zero", "usage", "is not a plain file"),
        ("file:Bill>in/none.csv", "usage", "in/none.csv"),
        ("file:Bill>..", "usage", ".. is not a plain file"),
        ("file:Bill", "usage", "file:Label>path"),
        ("file:Bill>in/large.csv", "limit", "MAX_RENDER_FILE_BYTES"),
        (&many, "limit", "MAX_RENDER_FILES"),
    ] {
        let refused = home.call(&format!("{render} {step}"), "", false);
        assert_eq!(refused["code"], code, "{step}: {refused}");
        assert!(
            refused["error"].as_str().unwrap().contains(said),
            "{refused}"
        );
    }

    let peer = std::thread::spawn(move || -> std::io::Result<Value> {
        let (mut stream, _) = listener.accept()?;
        let mut reader = BufReader::new(&stream);
        let request = read_json(&mut reader)?;
        let mut data = [0; 7];
        reader.read_exact(&mut data)?;
        assert_eq!(&data, b"a,bca,b");
        writeln!(stream, r#"{{"ok":true,"result":{{"picture":"cG5n"}}}}"#)?;
        let (busy, _) = listener.accept()?;
        read_json(&mut BufReader::new(&busy))?;
        writeln!(
            &busy,
            r#"{{"ok":false,"error":{{"code":"busy","error":"b"}}}}"#
        )?;
        Ok(request)
    });
    let steps = "click:Go --do file:Bill>in/march.csv>in/april.csv --do file:Bill>in/march.csv";
    home.call(&format!("{render} {steps}"), "", true);
    let refused = home.call(&format!("{render} file:Bill>in/march.csv"), "", false);
    assert_eq!(refused["code"], "busy");
    let request = peer.join().unwrap()?;
    let sent = [
        "click:Go",
        "file:Bill>march.csv>april.csv",
        "file:Bill>march.csv",
    ];
    assert_eq!(request["args"]["do"], json!(sent));
    assert_eq!(request["args"]["files"], json!([3, 1, 3]));
    assert!(!request.to_string().contains("in/"));
    Ok(())
}
