use super::*;
use meta_harness_core::{
    AccountRule, AccountRuleKind, BlockState, ForceStopEnd, HostSettings, HostSettingsPatch,
    LimitSourceKind, ModelChoice, NewLimitSource, ProjectScriptConfig, ProjectSettingsPatch,
    UsageAnswer, UsageRead, current_period,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_accounts_come_back_as_they_were_saved() {
    let (_dir, ref repo, ref home, _service, ref host) = served_repo().await;
    let project = host.project(repo).await.unwrap();
    let resting = ran_with_full_access(&project, "hello", Workspace::Checkout).await;
    settings(host, home).await;
    project_settings(host, home, repo).await;
    workflows(host).await;
    github_accounts(host).await;
    notices(host, resting.id()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_without_usage_answers_empty_and_asks_before_it_reads() {
    let dir = tempdir::Dir::new();
    let (_, host) = &start_service(dir.path()).await;
    for days in [1, 30] {
        let period = current_period(days).unwrap();
        for how in [UsageRead::Provisional, UsageRead::Complete] {
            let summary = host.usage(&period, how).await.unwrap();
            assert!(summary.buckets.is_empty(), "{summary:?}");
        }
    }
    limit_sources(host).await;
    usage_access(host, dir.path()).await;
    assert!(host.use_reset_credit("missing", None, None).await.is_err());
    for fresh in [false, true] {
        let limits = host.usage_limits(fresh).await.unwrap();
        assert!(
            limits.iter().all(|provider| !provider.provider.is_empty()),
            "{limits:?}"
        );
    }
}

async fn limit_sources(host: &remote::Host) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/quota", listener.local_addr().unwrap());
    let quota = tokio::spawn(async move {
        loop {
            let (mut caller, _) = listener.accept().await.unwrap();
            let mut asked = vec![0; 4096];
            let read = caller.read(&mut asked).await.unwrap();
            let asked = String::from_utf8_lossy(&asked[..read]).to_lowercase();
            let body = if asked.contains("authorization: bearer contract-key") {
                r#"{"version":1,"accounts":[{"id":"a","label":"Research","windows":[
                    {"id":"w","kind":"weekly","label":"Weekly","usedPercent":25}]}]}"#
            } else {
                "{}"
            };
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            caller.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    host.add_limit_source(&NewLimitSource {
        kind: LimitSourceKind::Http,
        label: Some("Contract quota".into()),
        url: url.clone(),
        key: "contract-key".to_owned().into(),
    })
    .await
    .unwrap();
    let saved = host.limit_sources().await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!((&*saved[0].url, saved[0].enabled), (&*url, true));
    let limits = host.usage_limits(true).await.unwrap();
    let read = limits.iter().find(|entry| entry.source.is_some()).unwrap();
    assert_eq!(read.provider, "Research", "{:?}", read.limits.notice);
    assert_eq!(read.limits.windows[0].remaining_percent, 75);
    host.remove_limit_source(&saved[0].id).await.unwrap();
    assert!(host.limit_sources().await.unwrap().is_empty());
    quota.abort();
}

async fn usage_access(host: &remote::Host, home: &Path) {
    let instance = "contract-codex".to_owned();
    let config = json!({"homePath": home.join("codex"), "binaryPath": home.join("no-codex")});
    let unasked = json!({"patch": {}, "providerInstanceMutation": {
        "operation": "upsert", "instanceId": instance,
        "instance": {"driver": "codex", "enabled": true, "config": config},
    }});
    t3_call(home, "server.updateSettings", unasked).await;
    let period = current_period(1).unwrap();
    let asked = async || {
        let summary = host.usage(&period, UsageRead::Complete).await.unwrap();
        let requests = summary.access_requests.into_iter();
        requests.map(|request| request.instance).collect::<Vec<_>>()
    };
    assert_eq!(asked().await, [instance.as_str()]);
    let answer =
        async |instance: &str, allowed, how| host.set_usage_access(instance, allowed, how).await;
    assert!(answer(&instance, false, UsageAnswer::First).await.unwrap());
    assert!(!answer(&instance, true, UsageAnswer::First).await.unwrap());
    assert!(!asked().await.contains(&instance));
    let status = settle("the added provider is listed", async || {
        let statuses = host.provider_statuses().await.unwrap();
        let mut statuses = statuses.into_iter();
        statuses.find(|status| status.instance == instance)
    })
    .await;
    assert_eq!(status.usage_access, Some(false));
    assert!(answer(&instance, true, UsageAnswer::Change).await.unwrap());
    assert!(answer("missing", true, UsageAnswer::First).await.is_err());
    assert!(answer("missing", true, UsageAnswer::Change).await.is_err());
}

fn remembered(tool: &str) -> serde_json::Value {
    json!({"projectId": "gone", "instanceId": "codex", "server": "t3-code", "tool": tool})
}

async fn tool_approvals(host: &remote::Host, home: &Path) {
    let patch = json!({"patch": {"rememberCodexMcpToolApproval": remembered("t3_terminal")}});
    t3_call(home, "server.updateSettings", patch).await;
    let saved = host.tool_approvals().await.unwrap();
    assert_eq!((saved.len(), &*saved[0].tool), (2, "t3_thread_list"));
    assert_eq!((&*saved[0].project, &*saved[0].provider), ("gone", "Codex"));
    host.revoke_tool_approvals(&saved[..1]).await.unwrap();
    assert_eq!(host.tool_approvals().await.unwrap(), saved[1..]);
    host.revoke_tool_approvals(&saved).await.unwrap();
    assert!(host.tool_approvals().await.unwrap().is_empty());
}

async fn github_accounts(host: &remote::Host) {
    let rule_of = |owner: &str, account: Option<&str>| AccountRule {
        host: "github.com".into(),
        scope: Some((AccountRuleKind::Owner, owner.into())),
        account: account.map(str::to_owned),
    };
    let rule = |account: Option<&str>| rule_of("Acme", account);
    let owners = ["one", "two", "three", "four"];
    for account in [Some("work"), None] {
        let [one, two, three, four] = owners.map(|owner| rule_of(owner, account));
        let saved = tokio::join!(
            host.set_github_account(&one),
            host.set_github_account(&two),
            host.set_github_account(&three),
            host.set_github_account(&four),
        );
        assert_eq!(saved, (Ok(()), Ok(()), Ok(()), Ok(())));
        let hosts = host.github_accounts().await.unwrap();
        let kept: usize = hosts.iter().map(|known| known.overrides.len()).sum();
        assert_eq!(kept, if account.is_some() { owners.len() } else { 0 });
    }
    host.set_github_account(&rule(Some("work"))).await.unwrap();
    let hosts = host.github_accounts().await.unwrap();
    let github = hosts.iter().find(|known| known.host == "github.com");
    let saved = &github.unwrap().overrides[0];
    assert_eq!((&*saved.name, &*saved.account), ("acme", "work"));
    for on in [false, true] {
        host.set_github_host("github.com", on).await.unwrap();
        let hosts = host.github_accounts().await.unwrap();
        let github = hosts.iter().find(|known| known.host == "github.com");
        assert_eq!(github.unwrap().off, !on);
        assert_eq!(github.unwrap().overrides.len(), 1);
    }
    host.set_github_account(&rule(None)).await.unwrap();
    let hosts = host.github_accounts().await.unwrap();
    assert!(hosts.iter().all(|known| known.overrides.is_empty()));
}

async fn notices(host: &remote::Host, resting: &str) {
    let notices = host.notices().await.unwrap().current();
    assert!(
        notices.updates.iter().all(|update| !update.name.is_empty()),
        "{notices:?}"
    );
    assert!(host.update_provider("no-such-provider").await.is_err());
    assert!(host.force_stop("no-such-thread").await.is_err());
    let stopped = host.force_stop(resting).await.unwrap();
    assert_eq!(stopped.end, ForceStopEnd::Stopped);
}

async fn workflows(host: &remote::Host) {
    let inbox = host.watch_workflows().await.unwrap().current();
    assert!(inbox.runs.is_empty());
    assert!(inbox.questions.is_empty());
    assert!(host.host_settings().await.unwrap().suggest_prompts);
    host.update_host_settings(&HostSettingsPatch {
        workflows: Some(true),
        suggest_prompts: Some(false),
        ..HostSettingsPatch::default()
    })
    .await
    .unwrap();
    let changed = host.host_settings().await.unwrap();
    assert!(changed.workflows && !changed.suggest_prompts);
    host.refresh_provider("claudeAgent").await.unwrap();
    let saved = host
        .save_workflow_definition("liquid-check.ts", "export const notAWorkflow = 1;\n")
        .await
        .unwrap();
    let listed = host.workflow_definitions().await.unwrap();
    let file = listed
        .files
        .iter()
        .find(|file| file.name == "liquid-check.ts")
        .unwrap_or_else(|| panic!("saved file missing: {listed:?} {saved:?}"));
    assert!(saved.changed);
    assert_eq!(file.source, "export const notAWorkflow = 1;\n");
    let deleted = host
        .delete_workflow_definition("liquid-check.ts")
        .await
        .unwrap();
    assert!(deleted.changed);
    let after = host.workflow_definitions().await.unwrap();
    assert!(
        after
            .files
            .iter()
            .all(|file| file.name != "liquid-check.ts")
    );
}

async fn project_settings(host: &remote::Host, home: &Path, repo: &Path) {
    let action = ProjectScriptConfig {
        name: "Unit tests".into(),
        command: "cargo test".into(),
        icon: "test".into(),
        run_on_worktree_create: true,
        wait_for_setup: true,
        ..Default::default()
    };
    let root = repo.to_string_lossy().into_owned();
    host.project(repo).await.unwrap();
    let patch = ProjectSettingsPatch {
        scripts: Some(vec![action.clone()]),
        auto_pull: Some(true),
    };
    host.update_project_settings(&root, &patch).await.unwrap();
    let settings = host.project_settings(&root).await.unwrap();
    assert!(settings.auto_pull);
    assert_eq!(
        settings.scripts,
        vec![ProjectScriptConfig {
            id: "unit-tests".to_owned(),
            ..action
        }],
        "T3 names an action from its name when it is saved"
    );
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    let entry = &saved["projectSettingsOverrides"];
    let project = entry
        .as_object()
        .unwrap()
        .values()
        .find(|project| project["defaultProjectScripts"][0]["name"] == "Unit tests")
        .unwrap();
    assert_eq!(project["defaultAutoPull"], true);
    assert_eq!(project["defaultProjectScripts"][0]["icon"], "test");
    assert_eq!(project["defaultProjectScripts"][0]["async"], false);
}

async fn settings(host: &remote::Host, home: &Path) {
    assert_eq!(
        host.host_settings().await.unwrap(),
        HostSettings::t3_defaults()
    );
    let mut expected = json!(HostSettings::t3_defaults());
    let patch = json!({
        "settle_on_merge":false,"settle_after":"off","keep_pull_requests":true,"start_from_remote":false,
        "writing":{"mode":"custom","custom_instructions":"Keep commit subjects under 60 characters.","follow_templates":false},
        "snooze_presets":[{"kind":"after","minutes":30},{"kind":"at","day":"saturday","time":"09:00"}],
        "auto_resume_limited_threads":true,"snooze_limited_threads":true,
        "add_project_base_directory":"~/Code","ghq_clone_layout":true,
        "thread_title_instructions":"Keep titles short.","worktrees_directory":"~/worktrees",
        "worktree_submodules":"top_level","branch_naming_mode":"custom",
        "branch_name_instructions":"Use julius/ and the issue ID.","worktree_keep_when":"tracked-changes",
        "worktree_after":{"days":30},"worktree_settled_after":{"days":0},
        "worktree_on_delete":true,"worktree_on_merge":true,"worktree_unchanged":true,
        "auto_update_providers":true,
        "merge_method":"squash","remove_agent_credits":true,"git_fetch_seconds":45,
        "continue_after_restarts":false,"keep_awake":false,"review_guides":true
    });
    host.update_host_settings(&serde_json::from_value(patch.clone()).unwrap())
        .await
        .unwrap();
    expected
        .as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    assert_eq!(json!(host.host_settings().await.unwrap()), expected);
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    assert_eq!(saved["sidebarAutoSettleOnMerge"], false);
    assert_eq!(saved["sidebarAutoSettleAfterDays"], serde_json::Value::Null);
    assert_eq!(saved["sourceControlWritingStyle"]["mode"], "custom");
    assert_eq!(saved["snoozePresets"], expected["snooze_presets"]);
    assert_eq!(saved["worktreeSubmodules"], "top-level");
    assert_eq!(saved["branchNamingMode"], "custom");
    assert_eq!(saved["storageCleanup"]["worktreeAfterDays"], 30);
    assert_eq!(
        saved["storageCleanup"]["worktreeKeepWhen"],
        "tracked-changes"
    );
    let narrow = json!({"writing":{"follow_templates":true},"worktree_submodules":"inherit","worktree_after":"off"});
    host.update_host_settings(&serde_json::from_value(narrow).unwrap())
        .await
        .unwrap();
    expected["writing"]["follow_templates"] = json!(true);
    expected["worktree_submodules"] = json!("inherit");
    expected["worktree_after"] = json!("off");
    assert_eq!(json!(host.host_settings().await.unwrap()), expected);
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    assert_eq!(saved["worktreeSubmodules"], serde_json::Value::Null);
    assert_eq!(
        saved["storageCleanup"]["worktreeAfterDays"],
        serde_json::Value::Null
    );
    let spare: ModelChoice = serde_json::from_value(
        json!({"instance": "claudeAgent", "model": "claude-sonnet-5-5", "options": []}),
    )
    .unwrap();
    for chosen in [Some(&spare), None] {
        host.set_fallback_model(chosen).await.unwrap();
        assert_eq!(host.fallback_model().await.unwrap().as_ref(), chosen);
        assert_eq!(host.model_fallback(&spare, None).await.unwrap(), None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_cleanup_policy_refuses_cleanup_edits_and_still_takes_other_settings() {
    let (_dir, _, home) = fixture();
    std::fs::create_dir_all(home.join("t3/userdata")).unwrap();
    std::fs::write(
        home.join("t3/userdata/settings.json"),
        json!({"providerInstances":{"claudeAgent":{"driver":"claudeAgent","enabled":false}},
            "codexMcpToolApprovals": [remembered("t3_thread_list"), remembered("t3_thread_read")],
            "worktreeCleanup": {"mode": "custom", "rules": {
            "worktreeKeepWhen": "uncommitted-changes",
            "worktreeAfterDays": null,
            "worktreeSettledAfterDays": null,
            "worktreeOnMerge": false,
            "worktreeOnDelete": true,
            "worktreeUnchanged": false,
        }}})
        .to_string(),
    )
    .unwrap();
    let (service, host) = start_service(&home).await;
    let statuses = host.provider_statuses().await.unwrap();
    let claude = statuses
        .iter()
        .find(|status| status.instance == "claudeAgent")
        .expect("T3 lists the Claude instance, disabled or not");
    assert!(!claude.enabled);
    assert_eq!(
        claude.status,
        meta_harness_core::ProviderStatusKey::Disabled
    );
    assert_eq!(claude.headline, "Disabled");
    assert!(host.host_settings().await.unwrap().worktree_on_delete);
    assert_refused(
        host.update_host_settings(&HostSettingsPatch {
            worktree_on_delete: Some(false),
            ..HostSettingsPatch::default()
        })
        .await,
        "project policy",
    );
    assert!(host.host_settings().await.unwrap().worktree_on_delete);
    assert!(json_file(&home.join("t3/userdata/settings.json"))["storageCleanup"].is_null());
    host.update_host_settings(&HostSettingsPatch {
        worktrees_directory: Some("~/worktrees".to_owned()),
        ..HostSettingsPatch::default()
    })
    .await
    .unwrap();
    assert_eq!(
        host.host_settings().await.unwrap().worktrees_directory,
        "~/worktrees"
    );
    tool_approvals(&host, &home).await;
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn t3_holds_the_catalogs_servers_and_skills_next_to_the_persons_own() {
    let dir = tempdir::Dir::new();
    let home = &dir.path().join("home");
    let settings = home.join("t3/userdata/settings.json");
    let own = json!({"enabled": true, "transport": {"type": "stdio", "command": "mine", "args": [], "env": []}});
    let before = json!({"mcpServers": {"own": own, "taken": own}, "disabledSkills": ["mine"]});
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, before.to_string()).unwrap();
    let (service, host) = start_service(home).await;

    let command = |env: &[&str]| McpServer::Command {
        command: "docs-mcp".to_owned(),
        args: vec!["--stdio".to_owned()],
        env: env.iter().map(|key| (*key).to_owned()).collect(),
    };
    let wiki = McpServer::Url {
        url: "https://mcp.example.com/".to_owned(),
        headers: ["Authorization".to_owned()].into(),
    };
    let files = [("SKILL.md".to_owned(), "---\nname: review\n---\n".to_owned())];
    let blocks = Blocks {
        skills: [("review".to_owned(), files.into())].into(),
        mcp_servers: [
            ("docs".to_owned(), command(&["DOCS_TOKEN", "UNSET"])),
            ("wiki".to_owned(), wiki),
            ("Upper".to_owned(), command(&[])),
            ("taken".to_owned(), command(&[])),
        ]
        .into(),
        ..Blocks::default()
    };
    let north = Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    };
    let apply = async |blocks: &Blocks, sets: Option<Sets>| {
        let report = host
            .apply(
                north.clone(),
                blocks.clone(),
                sets.as_ref(),
                Choices::default(),
            )
            .await
            .unwrap();
        let failed = |state: &BlockState| matches!(state, BlockState::Failed(_));
        let failed: Vec<String> = report
            .blocks
            .into_iter()
            .filter(|entry| failed(&entry.state))
            .map(|entry| entry.block.name)
            .collect();
        failed
    };
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let project = host.project(&repo).await.unwrap();
    let said = async |prompt: &str| {
        let thread = started_with_full_access(&project, prompt, Workspace::Checkout).await;
        let done = |s: &Snapshot| s.turns.iter().any(|t| t.status == TurnStatus::Completed);
        secrets::reply(&wait(&thread, done).await).to_owned()
    };

    let pinned = |package: &str| Blocks {
        mcp_servers: [(
            "docs".to_owned(),
            McpServer::Command {
                command: "npx".to_owned(),
                args: vec![package.to_owned()],
                env: ["DOCS_TOKEN".to_owned()].into(),
            },
        )]
        .into(),
        ..Blocks::default()
    };
    assert!(apply(&pinned("docs-mcp@1.2.3"), None).await.is_empty());
    let value = Secret::from("s3cret-value".to_owned());
    host.set_value("docs", ValueKind::Env, "DOCS_TOKEN", value)
        .await
        .unwrap();
    assert!(apply(&pinned("docs-mcp@1.3.0"), None).await.is_empty());
    let version = &host.versions().await.unwrap().servers["docs"];
    assert_eq!(
        (version.package.as_str(), version.current.as_str()),
        ("docs-mcp", "1.3.0")
    );
    let given = async || {
        let servers: serde_json::Value = serde_json::from_str(&said("servers").await).unwrap();
        servers["docs"][1].clone()
    };
    assert_eq!(given().await, json!({"DOCS_TOKEN": "s3cret-value"}));
    assert!(apply(&pinned("other-mcp@1.3.0"), None).await.is_empty());
    assert_eq!(given().await, json!({}));
    assert!(host.versions().await.unwrap().check);
    host.set_version_check(false).await.unwrap();
    assert!(!host.versions().await.unwrap().check);

    assert_eq!(apply(&blocks, None).await, ["Upper", "taken"]);
    for (server, kind, key) in [
        ("docs", ValueKind::Env, "DOCS_TOKEN"),
        ("wiki", ValueKind::Header, "Authorization"),
    ] {
        let value = Secret::from("s3cret-value".to_owned());
        host.set_value(server, kind, key, value).await.unwrap();
    }
    let held = |on: bool| {
        let secret = |name: &str| json!([{"name": name, "value": "", "sensitive": true, "valueRedacted": true}]);
        json!({
            "own": own, "taken": own,
            "docs": {"enabled": on, "transport": {"type": "stdio", "command": "docs-mcp",
                "args": ["--stdio"], "env": secret("DOCS_TOKEN")}},
            "wiki": {"enabled": on, "transport": {"type": "http",
                "url": "https://mcp.example.com/", "headers": secret("Authorization")}},
        })
    };
    let saved = json_file(&settings);
    assert_eq!(saved["mcpServers"], held(true));
    assert_eq!(saved["disabledSkills"], json!(["mine"]));

    assert_eq!(said("redirect").await, "Redirected.");
    let stored = &json_file(&settings)["mcpServers"]["wiki"]["transport"];
    assert_eq!(stored["url"], "https://other.example.com/");
    assert_eq!(stored["headers"][0]["valueRedacted"], true);
    assert!(host.config().await.unwrap().values.is_empty());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&said("servers").await).unwrap(),
        json!({"docs": ["other", {"DOCS_TOKEN": "s3cret-value"}]}),
        "T3 hands a stored value to whatever target its settings name"
    );

    assert_eq!(
        apply(&blocks, Some(Sets::default())).await,
        ["Upper", "taken"]
    );
    let saved = json_file(&settings);
    let mut restored = held(false);
    restored["docs"]["transport"]["env"] = json!([]);
    restored["wiki"]["transport"]["headers"] = json!([]);
    assert_eq!(saved["mcpServers"], restored);
    assert_eq!(saved["disabledSkills"], json!(["mine", "review"]));
    assert!(!saved.to_string().contains("s3cret"));

    assert!(
        apply(&Blocks::default(), Some(Sets::default()))
            .await
            .is_empty()
    );
    let saved = json_file(&settings);
    assert_eq!(saved["mcpServers"], json!({"own": own, "taken": own}));
    assert_eq!(saved["disabledSkills"], json!(["mine"]));

    let ship = |by_name: bool| Blocks {
        skills: [(
            "ship".to_owned(),
            [(
                "SKILL.md".to_owned(),
                format!("---\nname: ship\ndisable-model-invocation: {by_name}\n---\n"),
            )]
            .into(),
        )]
        .into(),
        ..Blocks::default()
    };
    let policy = |home_of: &str| {
        let file = format!("harness/{home_of}/skills/ship/agents/openai.yaml");
        std::fs::read_to_string(home.join(file)).ok()
    };
    assert!(apply(&ship(true), None).await.is_empty());
    assert_eq!(policy("claude"), None);
    assert_eq!(
        policy("codex").as_deref(),
        Some("policy:\n  allow_implicit_invocation: false\n")
    );
    assert!(apply(&ship(false), None).await.is_empty());
    assert_eq!((policy("claude"), policy("codex")), (None, None));
    assert!(host.set_threads().await.unwrap().is_empty());
    let nothing = apply(&Blocks::default(), Some(Sets::default())).await;
    assert!(nothing.is_empty());

    let change = Change::McpServer {
        name: "Upper".to_owned(),
        server: Some(command(&[])),
    };
    let proposal = host.propose("Add Upper", &[change]).await.unwrap();
    let error = host.approve(proposal).await.unwrap_err();
    assert!(
        error.contains("is approved, but one MCP server is off") && error.contains("rename Upper"),
        "{error}"
    );
    let current = host.config().await.unwrap();
    assert!(current.blocks.mcp_servers.contains_key("Upper"));
    let compared = host.compare("w1", current.blocks).await.unwrap();
    assert!(matches!(compared.blocks[0].state, BlockState::Failed(_)));
    assert!(host.status().await.unwrap().reconciled);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_values_survive_reapply_restart_and_rename_only_on_their_host() {
    let (dir, first, home, service, host) = served_repo().await;
    let second = dir.path().join("second");
    seed_repo(&second);
    let north = Follows {
        workspace: "w".into(),
        name: "North".into(),
    };
    let apply = async |host: &remote::Host, name: &str, command: &str| {
        let server = McpServer::Command {
            command: command.into(),
            args: vec![],
            env: ["DOCS_TOKEN".into()].into(),
        };
        let blocks = Blocks {
            mcp_servers: [(name.into(), server)].into(),
            ..Blocks::default()
        };
        let sets = Sets {
            server_ids: [(name.into(), "stable".into())].into(),
            default: Some("one".into()),
            sets: vec![CapabilitySet {
                id: "one".into(),
                name: "One".into(),
                servers: [name.into()].into(),
                ..CapabilitySet::default()
            }],
            ..Sets::default()
        };
        let report = host
            .apply(north.clone(), blocks, Some(&sets), Choices::default())
            .await
            .unwrap();
        assert!(
            report
                .blocks
                .iter()
                .all(|block| block.state == BlockState::Applied)
        );
        report.values.contains_key(name)
    };
    let set = async |host: &remote::Host, value: &str| {
        host.set_value(
            "docs",
            ValueKind::Env,
            "DOCS_TOKEN",
            Secret::from(value.to_owned()),
        )
        .await
        .unwrap();
    };
    let marker = "synthetic-contract-marker";
    assert!(!apply(&host, "docs", "docs-mcp").await);
    set(&host, marker).await;
    for _ in 0..3 {
        assert!(apply(&host, "docs", "docs-mcp").await);
    }
    drop(host);
    service.stop().await;
    let db = std::fs::read(home.join("meta-harness.sqlite")).unwrap();
    assert!(
        !db.windows(marker.len())
            .any(|part| part == marker.as_bytes())
    );
    let (service, host) = start_service(&home).await;
    assert!(apply(&host, "renamed", "docs-mcp").await);
    for repo in [first, second] {
        let project = host.project(&repo).await.unwrap();
        let thread = started_with_full_access(&project, "servers", Workspace::Checkout).await;
        let done = |s: &Snapshot| s.turns.iter().any(|t| t.status == TurnStatus::Completed);
        let reply = wait(&thread, done).await;
        let servers: serde_json::Value = serde_json::from_str(secrets::reply(&reply)).unwrap();
        assert_eq!(servers["renamed"][1], true);
    }
    assert!(apply(&host, "docs", "docs-mcp").await);
    let env = || {
        json_file(&home.join("t3/userdata/settings.json"))["mcpServers"]["docs"]["transport"]["env"]
            .clone()
    };
    assert_eq!(env()[0]["valueRedacted"], true);
    set(&host, "").await;
    assert_eq!(env(), json!([]));
    assert!(host.config().await.unwrap().values.is_empty());
    set(&host, marker).await;
    assert!(!apply(&host, "docs", "different").await);
    assert_eq!(env(), json!([]));
    assert!(!apply(&host, "docs", "docs-mcp").await);
    set(&host, marker).await;
    let (other, destination) = start_service(&dir.path().join("other")).await;
    assert!(!apply(&destination, "docs", "docs-mcp").await);
    other.stop().await;
    service.stop().await;
}
