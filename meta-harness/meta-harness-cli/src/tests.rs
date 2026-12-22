use std::path::PathBuf;

use meta_harness_core::{Access, AcpAgent, ClientKind, Service, ServiceConfig, remote};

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
#[tokio::test(flavor = "multi_thread")]
async fn the_host_and_agent_commands_reach_the_service_and_report_its_refusals() {
    let dir = Dir::new();
    let home = dir.join("home");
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
        home: home.clone(),
        t3,
        relay: PathBuf::from("meta"),
        acp_agents: vec![scripted],
    };
    let local = Some(vec![std::net::Ipv4Addr::LOCALHOST.into()]);
    let service = Service::start_with_remote(config, local).await.unwrap();
    let host = remote::Host::connect(&home, "cli").await.unwrap();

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
    let routine = [
        "routine", "add", "bot", "--every", "1h", "--prompt", "Check.",
    ];
    agents::agent(&host, &routine).await.unwrap();
    agents::agent(&host, &["routines", "bot"]).await.unwrap();
    let id = host.agent_routines("bot").await.unwrap()[0].id.clone();
    agents::agent(&host, &["routine", "remove", "bot", &id])
        .await
        .unwrap();
    agents::agent(&host, &["remove", "bot"]).await.unwrap();
    assert!(host.agents().await.unwrap().is_empty());
    for refused in [
        &["remove", "nobody"][..],
        &["routines", "nobody"],
        &[
            "routine", "add", "nobody", "--every", "1h", "--prompt", "Check.",
        ],
        &["routine", "remove", "nobody", "r1"],
        &["create", "bot", "--project", "/", "--model", "nosuch/model"],
        &["bogus"],
    ] {
        assert!(agents::agent(&host, refused).await.is_err(), "{refused:?}");
    }
    service.stop().await;
}
