use std::path::PathBuf;

use meta_harness_core::{
    Access, AcpAgent, ClientKind, Service, ServiceConfig, TurnStatus, current_period, remote,
};
use serde_json::{Value, json};

use crate::metrics::metrics;
use crate::prices::price;
use crate::runs::{End, attach, run};
use crate::schedule::schedule;
use crate::sessions::{open, sessions};
use crate::testing::{Dir, put};
use crate::{agents, hosts, value_from};

#[test]
fn a_value_from_standard_input_loses_only_its_one_line_end() {
    for (input, value) in [
        ("token\n", "token"),
        ("token\r\n", "token"),
        ("token", "token"),
        ("line one\nline two\n\n", "line one\nline two\n"),
    ] {
        assert_eq!(
            value_from(input.as_bytes(), false).unwrap(),
            value,
            "{input:?}"
        );
    }
    assert_eq!(
        value_from(&b" first \r\nsecond\n"[..], true).unwrap(),
        " first "
    );
    for empty in ["", "\n", "\r\n"] {
        assert!(value_from(empty.as_bytes(), false).is_err());
    }
    assert!(value_from(&[0xff, 0xfe][..], false).is_err());
}

#[cfg(unix)]
fn repository(dir: &std::path::Path) -> String {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("README.md"), "cli\n").unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=CLI",
            "-c",
            "user.email=cli@example.invalid",
            "add",
            ".",
        ],
        &[
            "-c",
            "user.name=CLI",
            "-c",
            "user.email=cli@example.invalid",
            "commit",
            "-qm",
            "start",
        ],
    ] {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .status();
        assert!(status.unwrap().success(), "git {args:?}");
    }
    repo.to_string_lossy().into_owned()
}

#[cfg(unix)]
async fn service(home: &std::path::Path) -> (Service, remote::Host) {
    let t3 = PathBuf::from(std::env::var_os("META_HARNESS_T3").expect("META_HARNESS_T3 is set"));
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../meta-harness-core/tests/fixtures/scripted_acp_agent.py"
    );
    let scripted = AcpAgent {
        id: "scripted".to_owned(),
        command: PathBuf::from("/usr/bin/python3"),
        args: vec![script.to_owned(), home.to_string_lossy().into_owned()],
        models: vec!["scripted".to_owned()],
    };
    let config = ServiceConfig {
        home: home.to_owned(),
        t3,
        meta: PathBuf::from("meta"),
        liq: PathBuf::from("liq"),
        acp_agents: vec![scripted],
    };
    let local = Some(vec![std::net::Ipv4Addr::LOCALHOST.into()]);
    let service = Service::start_with_remote(config, local).await.unwrap();
    let host = remote::Host::connect(home, "cli").await.unwrap();
    (service, host)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_host_and_agent_commands_reach_the_service_and_report_its_refusals() {
    let dir = Dir::new();
    used_model(&dir);
    let (service, host) = service(&dir.join("home")).await;
    prices(&host).await;

    hosts::remote(&host, &["status"]).await.unwrap();
    let off = hosts::invite(&host, &["--device"]).await.unwrap_err();
    assert!(off.contains("Remote access is off"), "{off}");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    hosts::remote(&host, &["on", "--port", &port.to_string()])
        .await
        .unwrap();
    hosts::remote(&host, &["status"]).await.unwrap();
    hosts::invite(&host, &["--host", "--access", "read-only"])
        .await
        .unwrap();
    let address = host.remote_status().await.unwrap().unwrap().addresses[0].clone();
    let code = host.invite(ClientKind::Device, Access::Auto).await.unwrap();
    remote::pair(&address, &code, "phone").await.unwrap();
    hosts::host(&host, &["list"]).await.unwrap();
    hosts::host(&host, &["revoke", "phone"]).await.unwrap();
    assert!(
        host.hosts()
            .await
            .unwrap()
            .clients
            .iter()
            .all(|c| c.name != "phone")
    );
    for refused in [
        &["revoke", "phone"][..],
        &["remove", "nobody"],
        &["add", "http://x", "1"],
    ] {
        assert!(hosts::host(&host, refused).await.is_err(), "{refused:?}");
    }
    hosts::remote(&host, &["off"]).await.unwrap();
    assert_eq!(host.remote_status().await.unwrap(), None);

    let repo = repository(&dir);
    let created = [
        "create",
        "bot",
        "--project",
        &repo,
        "--model",
        "scripted/scripted",
    ];
    agents::agent(&host, &created).await.unwrap();
    agents::agent(&host, &["list"]).await.unwrap();
    let every = ["add", "bot", "--every", "1h", "--prompt", "Check."];
    schedule(&host, &every).await.unwrap();
    let tasks = async || {
        let text = schedule(&host, &["list", "--json"]).await.unwrap();
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let listed = tasks().await;
    let id = listed[0]["id"].as_str().unwrap();
    assert_eq!(
        (&listed[0]["agent"], &listed[0]["prompt"]),
        (&json!("bot"), &json!("Check."))
    );
    for change in [
        &["edit", id, "--every", "2h", "--title", "Hourly"][..],
        &["pause", id],
    ] {
        schedule(&host, change).await.unwrap();
    }
    let listed = tasks().await;
    let hours = &listed[0]["schedule"]["every_ms"];
    assert_eq!(
        (&listed[0]["title"], hours, &listed[0]["enabled"]),
        (&json!("Hourly"), &json!(7_200_000), &json!(false))
    );
    assert_eq!(listed[0]["prompt"], "Check.");
    let text = schedule(&host, &["list"]).await.unwrap();
    assert!(text.contains("every 2h, paused  Hourly  (bot)"), "{text}");
    let days = async |flags: &[&str]| {
        schedule(&host, &[&["edit", id], flags].concat())
            .await
            .unwrap();
        let planned = &tasks().await[0]["schedule"];
        (planned["time_of_day"].clone(), planned["weekdays"].clone())
    };
    let refused = schedule(&host, &["edit", id, "--days", "mon"]).await;
    assert!(refused.unwrap_err().text.contains("--at"));
    assert_eq!(
        days(&["--at", "07:30", "--days", "mon,fri"]).await,
        (json!("07:30"), json!([1, 5]))
    );
    assert_eq!(
        days(&["--at", "08:00"]).await,
        (json!("08:00"), json!([1, 5]))
    );
    assert_eq!(days(&["--days", "tue"]).await, (json!("08:00"), json!([2])));
    schedule(&host, &["resume", id]).await.unwrap();
    let listed = tasks().await;
    assert_eq!(listed[0]["enabled"], true);
    schedule(&host, &["run", id]).await.unwrap();
    ran(&host, listed[0]["thread"].as_str().unwrap(), "Check.").await;
    schedule(&host, &["remove", id]).await.unwrap();
    assert_eq!(tasks().await, json!([]));
    assert!(schedule(&host, &["run", id]).await.is_err());
    agents::agent(&host, &["remove", "bot"]).await.unwrap();
    assert!(host.agents().await.unwrap().is_empty());
    for refused in [
        &["remove", "nobody"][..],
        &["create", "bot", "--project", "/", "--model", "nosuch/model"],
        &["bogus"],
    ] {
        assert!(agents::agent(&host, refused).await.is_err(), "{refused:?}");
    }
    let nobody = ["add", "nobody", "--every", "1h", "--prompt", "Check."];
    assert!(schedule(&host, &nobody).await.is_err());
    service.stop().await;
}

#[cfg(unix)]
fn used_model(dir: &std::path::Path) {
    let claude = dir.join("claude");
    let now = current_period(1).unwrap().until_time;
    let line = json!({
        "type": "assistant", "timestamp": now,
        "requestId": "one", "sessionId": "one",
        "message": {"id": "one", "model": "own-model",
            "usage": {"input_tokens": 1_000_000, "output_tokens": 500_000}},
    });
    put(claude.join("projects/p/one.jsonl"), format!("{line}\n"));
    let settings = json!({"providerInstances": {"own": {
        "driver": "claudeAgent", "usageAccess": "allowed", "config": {"homePath": claude},
    }}});
    put(
        dir.join("home/t3/userdata/settings.json"),
        settings.to_string(),
    );
}

#[cfg(unix)]
async fn prices(host: &remote::Host) {
    let used = async || {
        let used = metrics(host, &["--days", "2", "--json"]).await.unwrap();
        let used: Value = serde_json::from_str(&used).unwrap();
        let used = &used["models"][0];
        (
            used["model"].clone(),
            used["cost_usd"].clone(),
            used["unpriced_records"].clone(),
        )
    };
    let unknown = (json!("own-model"), json!(0.0), json!(1));
    assert_eq!(used().await, unknown);
    let other = ["set", "other", "--input", "3", "--output", "0"];
    price(host, &other).await.unwrap();
    let own = ["set", "own-model", "--input", "2", "--output", "8"];
    price(host, &own).await.unwrap();
    assert_eq!(used().await, (json!("own-model"), json!(6.0), json!(0)));
    price(host, &["map", "own-model", "other"]).await.unwrap();
    assert_eq!(used().await, (json!("other"), json!(3.0), json!(0)));
    let circle = price(host, &["map", "other", "own-model"]).await;
    assert!(circle.unwrap_err().contains("circle"));
    price(host, &["reset", "own-model"]).await.unwrap();
    assert_eq!(used().await, unknown);
    let left = price(host, &["list"]).await.unwrap();
    let left: Value = serde_json::from_str(&left).unwrap();
    let other = json!({"model": "other", "input": 3.0, "output": 0.0,
        "cache_read": null, "cache_write": null});
    assert_eq!(left, json!({"models": [other], "aliases": []}));
}

#[cfg(unix)]
async fn ran(host: &remote::Host, id: &str, prompt: &str) {
    for _ in 0..200 {
        let (_, thread) = open(host, id).await.unwrap();
        let turns = thread.turns().await.unwrap();
        if turns
            .iter()
            .any(|turn| turn.prompt.contains(prompt) && turn.status == TurnStatus::Completed)
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("{id} never ran {prompt:?}");
}

#[cfg(unix)]
async fn started(host: &remote::Host, repo: &str, text: &str, flags: &[&str]) -> (End, Value) {
    let mut out = Vec::new();
    let args = ["--json", "--project", repo, "--model", "scripted/scripted"];
    let args = [&args[..], flags, &[text]].concat();
    let end = run(host, &args, &mut out).await.unwrap();
    (end, serde_json::from_slice(&out).unwrap())
}

#[cfg(unix)]
async fn followed(host: &remote::Host, thread: &str) -> (End, Value) {
    let mut out = Vec::new();
    let end = attach(host, &[thread, "--json"], &mut out).await.unwrap();
    (end, serde_json::from_slice(&out).unwrap())
}

#[cfg(unix)]
async fn working(host: &remote::Host, id: &str) {
    for _ in 0..200 {
        let (_, thread) = open(host, id).await.unwrap();
        let turns = thread.turns().await.unwrap();
        if turns
            .last()
            .is_some_and(|turn| turn.status == TurnStatus::Running)
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("{id} never ran");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_script_starts_reads_answers_steers_and_stops_threads() {
    let dir = Dir::new();
    let (service, host) = service(&dir.join("home")).await;
    let repo = repository(&dir);

    let error = run(&host, &["Hi", "--project", &repo], &mut Vec::new()).await;
    let error = error.unwrap_err().text;
    assert!(error.contains("\n  scripted/scripted"), "{error}");

    let (end, asks) = started(&host, &repo, "ask", &[]).await;
    assert_eq!((end, &asks["status"]), (End::Waits, &json!("waiting")));
    let thread = asks["thread"].as_str().unwrap();
    let request = asks["requests"][0]["request"].as_str().unwrap();
    assert_eq!(asks["requests"][0]["asks"], "approval", "{asks}");
    let shown = sessions(&host, &["show", thread]).await.unwrap();
    assert!(
        shown.contains(&format!("meta sessions answer {thread} {request} ANSWER")),
        "{shown}"
    );
    let listed = sessions(&host, &["list", "--project", &repo])
        .await
        .unwrap();
    assert!(
        listed.starts_with(thread) && listed.contains("pending approval"),
        "{listed}"
    );
    for refused in [
        &["answer", thread, request, "maybe"][..],
        &["answer", thread, "other", "accept"],
        &["answer", thread, request],
        &["show", "nobody"],
        &["send", thread, " "],
        &["bogus"],
    ] {
        assert!(sessions(&host, refused).await.is_err(), "{refused:?}");
    }
    sessions(&host, &["answer", thread, request, "accept"])
        .await
        .unwrap();
    let (end, done) = followed(&host, thread).await;
    assert_eq!((end, &done["reply"]), (End::Completed, &json!("Approved.")));

    sessions(&host, &["send", thread, "Again"]).await.unwrap();
    let mut out = Vec::new();
    let end = attach(&host, &[thread], &mut out).await.unwrap();
    assert_eq!((end, &out[..]), (End::Completed, &b"Done.\n"[..]));
    let shown = sessions(&host, &["show", thread, "--messages", "1", "--json"]).await;
    let shown: Value = serde_json::from_str(&shown.unwrap()).unwrap();
    assert_eq!(
        (&shown["messages"][0]["text"], &shown["model"]),
        (&json!("Done."), &json!("scripted/scripted"))
    );
    assert_eq!(shown["permissions"], "approval-required");

    let link = dir.join("link");
    std::os::unix::fs::symlink(&repo, &link).unwrap();
    let link = link.to_string_lossy();
    let folder = dir.join("repo/inner");
    std::fs::create_dir_all(&folder).unwrap();
    let inner = format!("{link}/inner");
    let linked = sessions(&host, &["list", "--project", &inner]).await;
    assert!(linked.unwrap().starts_with(thread));
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let named = dir.join("named");
    std::os::unix::fs::symlink(&other, &named).unwrap();
    let named = named.to_string_lossy();
    host.add_project(&named).await.unwrap();
    let (_, there) = started(&host, &other.to_string_lossy(), "Hi", &[]).await;
    let there = there["thread"].as_str().unwrap();
    let (there, _) = open(&host, there).await.unwrap();
    assert_eq!(there.root, named);

    let (end, waits) = started(&host, &repo, "wait", &["--detach"]).await;
    assert_eq!(end, End::Completed);
    let waits = waits["thread"].as_str().unwrap();
    working(&host, waits).await;
    sessions(&host, &["send", waits, "Go on", "--steer"])
        .await
        .unwrap();
    let (end, steered) = followed(&host, waits).await;
    assert_eq!((end, &steered["reply"]), (End::Completed, &json!("Done.")));

    sessions(&host, &["send", waits, "wait"]).await.unwrap();
    let (stopped, followed) = tokio::join!(
        async {
            working(&host, waits).await;
            sessions(&host, &["stop", waits]).await
        },
        followed(&host, waits)
    );
    stopped.unwrap();
    assert_eq!(
        (followed.0, &followed.1["status"]),
        (End::Failed, &json!("stopped"))
    );

    let (end, parent) = started(&host, &repo, "delegate ask", &[]).await;
    assert_eq!((end, &parent["requests"]), (End::Waits, &json!([])));
    let parent = parent["thread"].as_str().unwrap();
    let children = sessions(&host, &["list", "--json"]).await.unwrap();
    let children: Value = serde_json::from_str(&children).unwrap();
    let child = children
        .as_array()
        .unwrap()
        .iter()
        .find(|listed| listed["state"] == "pending_approval" && listed["thread"] != parent)
        .unwrap()["thread"]
        .as_str()
        .unwrap();
    let asks = sessions(&host, &["show", child, "--json"]).await.unwrap();
    let asks: Value = serde_json::from_str(&asks).unwrap();
    let request = asks["requests"][0]["request"].as_str().unwrap();
    sessions(&host, &["answer", child, request, "decline"])
        .await
        .unwrap();
    let mut out = Vec::new();
    attach(&host, &[parent], &mut out).await.unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(out.ends_with("Done.\n"), "{out}");
    let (end, woken) = self::followed(&host, parent).await;
    assert_eq!((end, &woken["reply"]), (End::Completed, &json!("Done.")));

    let (end, secret) = started(&host, &repo, "secret", &["--detach"]).await;
    assert_eq!(end, End::Completed);
    let secret = secret["thread"].as_str().unwrap();
    let (end, asks) = self::followed(&host, secret).await;
    assert_eq!(
        (end, &asks["requests"][0]["asks"]),
        (End::Waits, &json!("secret"))
    );
    let request = asks["requests"][0]["request"].as_str().unwrap();
    let refused = sessions(&host, &["answer", secret, request, "tok_1"]).await;
    assert!(refused.unwrap_err().text.contains("enter it in Liquid"));

    let used = metrics(&host, &["--days", "7", "--json"]).await.unwrap();
    let used: Value = serde_json::from_str(&used).unwrap();
    assert_eq!(
        (&used["days"], used["models"].is_array()),
        (&json!(7), true)
    );
    service.stop().await;
}

#[test]
fn proposals_keep_arrays_and_reject_duplicate_files() {
    let skill = r#"{"skill":{"name":"guide","files":{"SKILL.md":"read"}}}"#;
    assert!(
        crate::submission(&format!("[{skill}]"))
            .unwrap()
            .sources
            .is_empty()
    );
    let sourced = format!(
        r#"{{"changes":[{skill}],"sources":{{"guide":{{"repository":"https://example.org/a","commit":"{}"}}}}}}"#,
        "a".repeat(40)
    );
    assert!(
        crate::submission(&sourced).unwrap().sources["guide"]
            .license
            .is_none()
    );
    assert!(
        crate::submission(&sourced.replace("\"read\"", "\"read\",\"SKILL.md\":\"other\""))
            .unwrap_err()
            .to_string()
            .contains("SKILL.md")
    );
}
