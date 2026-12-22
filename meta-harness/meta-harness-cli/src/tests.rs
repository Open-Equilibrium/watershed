use std::path::PathBuf;

use meta_harness_core::{Access, AcpAgent, ClientKind, Service, ServiceConfig, remote};
use serde_json::{Value, json};

use crate::schedule::schedule;
use crate::testing::Dir;
use crate::{agents, hosts, value_from};

#[test]
fn a_value_from_standard_input_loses_only_its_one_line_end() {
    for (input, value) in [
        ("token\n", "token"),
        ("token\r\n", "token"),
        ("token", "token"),
        ("line one\nline two\n\n", "line one\nline two\n"),
    ] {
        assert_eq!(value_from(input.as_bytes()).unwrap(), value, "{input:?}");
    }
    assert!(value_from(&[0xff, 0xfe][..]).is_err());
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
        relay: PathBuf::from("meta"),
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
    let (service, host) = service(&dir.join("home")).await;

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
    schedule(&host, &["resume", id]).await.unwrap();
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
