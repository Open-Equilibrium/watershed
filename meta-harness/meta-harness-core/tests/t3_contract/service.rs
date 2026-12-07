use super::*;
use meta_harness_core::{
    BranchNamingMode, HostSettings, HostSettingsPatch, KeepWhen, Retention, SettleAfter, SnoozeDay,
    SnoozePreset, WorktreeSubmodules, WritingMode, WritingStyle, WritingStylePatch,
    default_snooze_presets,
};

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_stops_the_t3_server_a_dead_host_left_behind() {
    let (_dir, _repo, home) = fixture();
    let first = host(&home).await;
    std::mem::forget(first);
    let second = host(&home).await;
    second.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_server_record_never_stops_another_process() {
    let (dir, _repo, home) = fixture();
    let other_home = dir.path().join("other");
    let other = host(&other_home).await;
    let record = json_file(&other_home.join("userdata").join("server-runtime.json"));
    let address = record["origin"]
        .as_str()
        .unwrap()
        .trim_start_matches("http://");
    let mut sleeper = Command::new("sleep").arg("60").spawn().unwrap();
    for pid in [sleeper.id().into(), record["pid"].clone()] {
        std::fs::create_dir_all(home.join("userdata")).unwrap();
        std::fs::write(
            home.join("userdata").join("server-runtime.json"),
            serde_json::json!({ "pid": pid }).to_string(),
        )
        .unwrap();
        let host = host(&home).await;
        assert!(
            sleeper.try_wait().unwrap().is_none(),
            "the other program still runs"
        );
        assert!(
            std::net::TcpStream::connect(address).is_ok(),
            "the other folder's server still listens"
        );
        host.shutdown().await;
    }
    other.shutdown().await;
    sleeper.kill().unwrap();
    sleeper.wait().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_names_its_machine_kind_and_keeps_one_text_generation_model() {
    let (_dir, _repo, home) = fixture();
    std::fs::create_dir_all(home.join("t3/userdata")).unwrap();
    std::fs::write(
        home.join("t3/userdata/settings.json"),
        r#"{"environmentIcon":"laptop"}"#,
    )
    .unwrap();
    let (service, host) = start_service(&home).await;
    assert_eq!(host.environment_machine().await.unwrap(), "laptop");
    let text_generation = ModelChoice {
        instance: "claudeAgent".to_owned(),
        model: "claude-haiku-5-5".to_owned(),
        options: vec![("effort".to_owned(), "high".to_owned())],
    };
    host.set_text_generation_model(&text_generation)
        .await
        .unwrap();
    assert_eq!(
        host.text_generation_model().await.unwrap(),
        Some(text_generation)
    );
    assert!(
        host.providers()
            .await
            .unwrap()
            .iter()
            .any(|p| p.instance == AGENT)
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn picking_a_text_generation_model_keeps_the_source_control_writer_model() {
    let (_dir, _repo, home) = fixture();
    std::fs::create_dir_all(home.join("t3/userdata")).unwrap();
    std::fs::write(
        home.join("t3/userdata/settings.json"),
        r#"{"sourceControlWriterModelSelection":{"instanceId":"claudeAgent","model":"claude-opus-5-5","options":[]}}"#,
    )
    .unwrap();
    let (service, host) = start_service(&home).await;
    assert_eq!(
        host.source_control_writer_model()
            .await
            .unwrap()
            .map(|choice| choice.model),
        Some("claude-opus-5-5".to_owned())
    );
    let text_generation = ModelChoice {
        instance: "claudeAgent".to_owned(),
        model: "claude-haiku-5-5".to_owned(),
        options: Vec::new(),
    };
    host.set_text_generation_model(&text_generation)
        .await
        .unwrap();
    assert_eq!(
        host.source_control_writer_model()
            .await
            .unwrap()
            .map(|choice| choice.model),
        Some("claude-opus-5-5".to_owned())
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_writes_its_source_control_writing_style_into_t3() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let defaults = WritingStyle {
        mode: WritingMode::RepoConventions,
        custom_instructions: String::new(),
        follow_templates: true,
    };
    assert_eq!(host.host_settings().await.unwrap().writing, defaults);
    let patch = HostSettingsPatch {
        writing: WritingStylePatch {
            mode: Some(WritingMode::Custom),
            custom_instructions: Some("Keep commit subjects under 60 characters.".to_owned()),
            follow_templates: Some(false),
        },
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&patch).await.unwrap();
    assert_eq!(
        host.host_settings().await.unwrap().writing,
        WritingStyle {
            mode: WritingMode::Custom,
            custom_instructions: "Keep commit subjects under 60 characters.".to_owned(),
            follow_templates: false,
        }
    );
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    assert_eq!(saved["sourceControlWritingStyle"]["mode"], "custom");
    let templates_only = HostSettingsPatch {
        writing: WritingStylePatch {
            follow_templates: Some(true),
            ..WritingStylePatch::default()
        },
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&templates_only).await.unwrap();
    assert_eq!(
        host.host_settings().await.unwrap().writing,
        WritingStyle {
            mode: WritingMode::Custom,
            custom_instructions: "Keep commit subjects under 60 characters.".to_owned(),
            follow_templates: true,
        }
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_keeps_its_model_favorites_in_t3_settings() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    assert_eq!(host.favorites().await.unwrap(), Vec::new());
    let favorite = ModelFavorite {
        provider: "claudeAgent".to_owned(),
        model: "claude-haiku-5-5".to_owned(),
    };
    host.set_favorites(std::slice::from_ref(&favorite))
        .await
        .unwrap();
    assert_eq!(host.favorites().await.unwrap(), vec![favorite]);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_writes_its_threads_and_worktrees_settings_into_t3() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    assert_eq!(
        host.host_settings().await.unwrap(),
        HostSettings {
            settle_on_merge: true,
            settle_after: SettleAfter::Days(7),
            keep_pull_requests: false,
            start_from_remote: true,
            writing: WritingStyle {
                mode: WritingMode::RepoConventions,
                custom_instructions: String::new(),
                follow_templates: true,
            },
            snooze_presets: default_snooze_presets(),
            auto_resume_limited_threads: false,
            snooze_limited_threads: false,
            add_project_base_directory: String::new(),
            ghq_clone_layout: false,
            thread_title_instructions: String::new(),
            worktrees_directory: String::new(),
            worktree_submodules: WorktreeSubmodules::Inherit,
            branch_naming_mode: BranchNamingMode::Static,
            branch_name_prefix: "t3".to_owned(),
            branch_name_instructions: String::new(),
            worktree_keep_when: KeepWhen::UncommittedChanges,
            worktree_after: Retention::Off,
            worktree_settled_after: Retention::Off,
            worktree_on_delete: false,
            worktree_on_merge: false,
            worktree_unchanged: false,
        }
    );
    let patch = HostSettingsPatch {
        settle_on_merge: Some(false),
        settle_after: Some(SettleAfter::Off),
        keep_pull_requests: Some(true),
        start_from_remote: Some(false),
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&patch).await.unwrap();
    assert_eq!(
        host.host_settings().await.unwrap(),
        HostSettings {
            settle_on_merge: false,
            settle_after: SettleAfter::Off,
            keep_pull_requests: true,
            start_from_remote: false,
            writing: WritingStyle {
                mode: WritingMode::RepoConventions,
                custom_instructions: String::new(),
                follow_templates: true,
            },
            snooze_presets: default_snooze_presets(),
            auto_resume_limited_threads: false,
            snooze_limited_threads: false,
            add_project_base_directory: String::new(),
            ghq_clone_layout: false,
            thread_title_instructions: String::new(),
            worktrees_directory: String::new(),
            worktree_submodules: WorktreeSubmodules::Inherit,
            branch_naming_mode: BranchNamingMode::Static,
            branch_name_prefix: "t3".to_owned(),
            branch_name_instructions: String::new(),
            worktree_keep_when: KeepWhen::UncommittedChanges,
            worktree_after: Retention::Off,
            worktree_settled_after: Retention::Off,
            worktree_on_delete: false,
            worktree_on_merge: false,
            worktree_unchanged: false,
        }
    );
    let saved: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("t3/userdata/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["sidebarAutoSettleOnMerge"], false);
    assert_eq!(saved["sidebarAutoSettleAfterDays"], serde_json::Value::Null);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_shows_the_worktree_rules_t3_applies_under_its_cleanup_policy() {
    let (_dir, _repo, home) = fixture();
    std::fs::create_dir_all(home.join("t3/userdata")).unwrap();
    std::fs::write(
        home.join("t3/userdata/settings.json"),
        r#"{"storageCleanup":{"worktreeAfterDays":30,"worktreeOnMerge":true},
            "worktreeCleanup":{"mode":"custom","rules":{"worktreeKeepWhen":"any-local-files",
            "worktreeAfterDays":14,"worktreeSettledAfterDays":null,"worktreeOnMerge":false,
            "worktreeOnDelete":false,"worktreeUnchanged":false}}}"#,
    )
    .unwrap();
    let (service, host) = start_service(&home).await;
    let settings = host.host_settings().await.unwrap();
    assert_eq!(settings.worktree_after, Retention::Days(14));
    assert!(!settings.worktree_on_merge);
    assert_eq!(settings.worktree_keep_when, KeepWhen::AnyLocalFiles);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_writes_its_threads_settings_into_t3() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let presets = vec![
        SnoozePreset::After { minutes: 30 },
        SnoozePreset::At {
            day: SnoozeDay::Saturday,
            time: "09:00".to_owned(),
        },
    ];
    let patch = HostSettingsPatch {
        snooze_presets: Some(presets.clone()),
        auto_resume_limited_threads: Some(true),
        snooze_limited_threads: Some(true),
        add_project_base_directory: Some("~/Code".to_owned()),
        ghq_clone_layout: Some(true),
        thread_title_instructions: Some("Keep titles short.".to_owned()),
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&patch).await.unwrap();
    let settings = host.host_settings().await.unwrap();
    assert_eq!(settings.snooze_presets, presets);
    assert!(settings.auto_resume_limited_threads && settings.snooze_limited_threads);
    assert_eq!(settings.add_project_base_directory, "~/Code");
    assert!(settings.ghq_clone_layout);
    assert_eq!(settings.thread_title_instructions, "Keep titles short.");
    let saved: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("t3/userdata/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        saved["snoozePresets"],
        serde_json::json!([
            {"kind": "after", "minutes": 30},
            {"kind": "at", "day": "saturday", "time": "09:00"},
        ])
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_writes_its_worktrees_settings_into_t3() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let patch = HostSettingsPatch {
        worktrees_directory: Some("~/worktrees".to_owned()),
        worktree_submodules: Some(WorktreeSubmodules::TopLevel),
        branch_naming_mode: Some(BranchNamingMode::Custom),
        branch_name_instructions: Some("Use julius/ and the issue ID.".to_owned()),
        worktree_keep_when: Some(KeepWhen::TrackedChanges),
        worktree_after: Some(Retention::Days(30)),
        worktree_settled_after: Some(Retention::Days(0)),
        worktree_on_delete: Some(true),
        worktree_on_merge: Some(true),
        worktree_unchanged: Some(true),
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&patch).await.unwrap();
    let settings = host.host_settings().await.unwrap();
    assert_eq!(settings.worktrees_directory, "~/worktrees");
    assert_eq!(settings.worktree_submodules, WorktreeSubmodules::TopLevel);
    assert_eq!(settings.branch_naming_mode, BranchNamingMode::Custom);
    assert_eq!(
        settings.branch_name_instructions,
        "Use julius/ and the issue ID."
    );
    assert_eq!(settings.worktree_keep_when, KeepWhen::TrackedChanges);
    assert_eq!(settings.worktree_after, Retention::Days(30));
    assert_eq!(settings.worktree_settled_after, Retention::Days(0));
    assert!(settings.worktree_on_delete && settings.worktree_on_merge);
    assert!(settings.worktree_unchanged);
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    assert_eq!(saved["worktreeSubmodules"], "top-level");
    assert_eq!(saved["branchNamingMode"], "custom");
    assert_eq!(saved["storageCleanup"]["worktreeAfterDays"], 30);
    assert_eq!(
        saved["storageCleanup"]["worktreeKeepWhen"],
        "tracked-changes"
    );
    let inherit = HostSettingsPatch {
        worktree_submodules: Some(WorktreeSubmodules::Inherit),
        worktree_after: Some(Retention::Off),
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&inherit).await.unwrap();
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    assert_eq!(saved["worktreeSubmodules"], serde_json::Value::Null);
    assert_eq!(
        saved["storageCleanup"]["worktreeAfterDays"],
        serde_json::Value::Null
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_service_admits_only_clients_with_its_token_and_owns_its_folder() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _repo, _) = fixture();
    let home = dir.path().join("meta");
    let service = Service::start(service_config(&home)).await.unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&home), 0o700);
    assert_eq!(mode(&home.join(CONNECTION_FILE)), 0o600);

    assert!(
        remote::Host::connect_to(&service.url, "mh-wrong", "test")
            .await
            .is_err()
    );
    let client = remote::Host::connect(&home, "test").await.unwrap();
    assert_eq!(client.status().await.unwrap().t3_version, t3_version());
    let second = Service::start(service_config(&home)).await;
    assert!(second.is_err_and(|e| e.contains("Another Meta-Harness service")));
    assert_handshake_cap(service.url.trim_start_matches("ws://")).await;

    service.stop().await;
    assert!(!home.join(CONNECTION_FILE).exists());
    assert!(
        client.status().await.is_err(),
        "a stopped service answers nothing"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_approved_configuration_reaches_the_harness_homes_t3_runs_them_in() {
    let (dir, _repo, _) = fixture();
    let home = dir.path().join("meta");
    let service = Service::start(service_config(&home)).await.unwrap();
    let client = remote::Host::connect(&home, "liquid").await.unwrap();
    let number = propose_rules(&client).await;
    let claude = home.join("harness/claude");
    let codex = home.join("harness/codex");
    assert!(
        !claude.join("CLAUDE.md").exists(),
        "no file before approval"
    );
    assert_eq!(client.approve(number).await.unwrap().revision, 1);
    assert_eq!(
        std::fs::read_to_string(claude.join("CLAUDE.md")).unwrap(),
        "Run the tests.\n"
    );
    assert_eq!(
        std::fs::read_to_string(codex.join("AGENTS.md")).unwrap(),
        "Run the tests.\n"
    );
    let log = client.log().await.unwrap();
    assert!(log.iter().all(|entry| entry.client == "liquid"), "{log:?}");

    let settings: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("t3/userdata/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        settings["providerInstances"][AGENT]["driver"], "acpRegistry",
        "the ACP agent stays"
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_or_dropped_service_ends_its_streams_and_a_client_goes_on_after_a_restart() {
    let (dir, repo, _) = fixture();
    let home = dir.path().join("meta");
    let (service, client) = start_service(&home).await;
    let mut statuses = client
        .project(&repo)
        .await
        .unwrap()
        .git()
        .watch()
        .await
        .unwrap();
    let before = client.status().await.unwrap();

    service.stop().await;
    assert!(client.status().await.is_err(), "nothing answers meanwhile");
    let ended = tokio::time::timeout(Duration::from_secs(10), async {
        while statuses.recv().await.is_some() {}
    })
    .await;
    assert!(ended.is_ok(), "a stream of the lost connection ends");

    let service = Service::start(service_config(&home)).await.unwrap();
    let after = client.status().await.unwrap();
    assert_eq!(after.revision, before.revision);
    assert!(client.project(&repo).await.is_ok());

    let _statuses = client
        .project(&repo)
        .await
        .unwrap()
        .git()
        .watch()
        .await
        .unwrap();
    let (url, token) = (service.url.clone(), service.token.clone());
    drop(service);
    assert!(!home.join(CONNECTION_FILE).exists());
    tokio::time::timeout(Duration::from_secs(10), async {
        while client.status().await.is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        while remote::Host::connect_to(&url, &token, "contract")
            .await
            .is_ok()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a dropped service ends its connections and stops listening");
    settle(
        &home,
        "the folder is still held by the dropped service's stream",
        |home| async move { Service::start(service_config(home)).await.ok() },
    )
    .await
    .stop()
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_service_refuses_a_client_that_names_no_api_version_or_another() {
    use tokio_tungstenite::tungstenite::{Error, http::StatusCode};
    let (dir, _repo, _) = fixture();
    let home = dir.path().join("meta");
    let service = Service::start(service_config(&home)).await.unwrap();
    let cases: [&[(&str, &str)]; 2] = [&[], &[("meta-harness-api", "1")]];
    for headers in cases {
        let request = upgrade(&service.url, &service.token, headers);
        let refused = match tokio_tungstenite::connect_async(request).await {
            Err(Error::Http(response)) => response,
            Ok(_) => panic!("the service admits a client with {headers:?}"),
            Err(other) => panic!("{other}"),
        };
        assert_eq!(refused.status(), StatusCode::UPGRADE_REQUIRED);
        let version = meta_harness_core::api::API_VERSION.to_string();
        assert_eq!(refused.headers()["meta-harness-api"], version.as_str());
    }
    service.stop().await;
}

async fn open_client(
    service: &Service,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let version = meta_harness_core::api::API_VERSION.to_string();
    let request = upgrade(
        &service.url,
        &service.token,
        &[("meta-harness-api", version.as_str())],
    );
    tokio_tungstenite::connect_async(request).await.unwrap().0
}

async fn disconnected_after_flood(
    service: &Service,
    text: &str,
    limit: Duration,
) -> Option<Duration> {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;
    let mut socket = open_client(service).await;
    let started = std::time::Instant::now();
    tokio::time::timeout(limit, async {
        loop {
            if socket
                .send(Message::Text(text.to_owned().into()))
                .await
                .is_err()
            {
                return;
            }
        }
    })
    .await
    .ok()
    .map(|()| started.elapsed())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_stops_reading_is_disconnected_and_one_that_reads_gets_every_reply() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let (dir, _repo, _home) = fixture();
    let (service, _local) = start_service(&dir.path().join("meta")).await;
    for text in [
        r#"{"id":1,"bogus":true}"#,
        r#"{"id":1,"call":{"host":"status"}}"#,
    ] {
        assert!(
            disconnected_after_flood(&service, text, Duration::from_secs(8))
                .await
                .is_some(),
            "a client that never reads its replies is disconnected: {text}"
        );
    }
    let mut socket = open_client(&service).await;
    for id in [1u64, 2] {
        let bogus = serde_json::json!({"id": id, "bogus": true});
        socket
            .send(Message::Text(bogus.to_string().into()))
            .await
            .unwrap();
    }
    let mut answered = Vec::new();
    for _ in 0..2 {
        let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
            panic!("a reply is text");
        };
        let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(
            reply["error"].as_str().is_some_and(|error| {
                error.starts_with(meta_harness_core::api::UNKNOWN_REQUEST)
            }),
            "{reply}"
        );
        answered.push(reply["id"].as_u64().unwrap());
    }
    answered.sort_unstable();
    assert_eq!(answered, [1, 2]);
    for id in 3..=302u64 {
        let call = serde_json::json!({"id": id, "call": {"host": "status"}});
        socket
            .send(Message::Text(call.to_string().into()))
            .await
            .unwrap();
        let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
            panic!("a reply is text");
        };
        let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(reply["id"], id);
        assert!(reply.get("ok").is_some(), "{reply}");
    }
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_stops_t3_and_the_agent_processes_it_started() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("wait", Workspace::Checkout, Permissions::FullAccess))
        .await
        .unwrap();
    until_running(&thread).await;
    let named = |home: &PathBuf| {
        let listing = Command::new("ps")
            .args(["-axww", "-o", "command="])
            .output();
        let listing = String::from_utf8_lossy(&listing.unwrap().stdout).into_owned();
        listing.contains(&*home.to_string_lossy())
    };
    settle(&home, "T3 and its agent running", |home| {
        std::future::ready(named(home).then_some(()))
    })
    .await;
    service.stop().await;
    settle(&home, "every process under the home ended", |home| {
        std::future::ready((!named(home)).then_some(()))
    })
    .await;
}
