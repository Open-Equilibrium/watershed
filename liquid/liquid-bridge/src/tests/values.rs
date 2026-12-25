use std::fmt::Debug;

use meta_harness_core::{
    Agent, AgentChange, AgentChangeKind, BrowserDownload, BrowserViewport, CategoryCost, ChatItem,
    ChecksState, GitHubStatus, Group, HostResources, IssueLinkedPullRequest, ItemDetail, ItemId,
    ItemKind, LimitSource, LimitsAccount, Lineage, LineageRow, ModelAlias, ModelChoice, ModelPrice,
    Pace, Permissions, Placement, PreviewAnnotation, ProjectScript, ProviderLimits,
    PullRequestState, Refs, Relation, RemoteBranches, Repository, SavedLimitSource,
    ServerBrowserTab, ServerBrowserTabState, Signals, SubagentAsk, SubagentRow, SubagentState,
    ThreadChange, ThreadPullRequest, ThreadState, ThreadSummary, TokenSplit, TurnId, Undoable,
    UsageAccessRequest, UsageBucket, UsageLimits, UsagePriceChange, UsageSource, UsageSummary,
    UsageWindow, WorkflowStepEntry,
};
use serde_json::json;

use crate::api::agents::{BridgeAgent, BridgeAgentChange};
use crate::api::browser::{BridgeServerBrowserTab, BridgeServerBrowserTabState};
use crate::api::git::{BridgeIssueLinkedPullRequest, BridgeRefs, BridgeRemoteBranches};
use crate::api::github::BridgeGitHubStatus;
use crate::api::session::{
    BridgePreviewAnnotation, BridgePreviewElement, BridgePreviewRect, BridgeStyleChange,
    BridgeThreadChange, BridgeThreadUndo,
};
use crate::api::usage::{
    BridgeModelAlias, BridgeModelPrice, BridgeProviderLimits, BridgeSavedLimitSource,
    BridgeUsagePriceChanges, BridgeUsageSummary,
};
use crate::api::workflows::BridgeWorkflowStep;
use crate::convert;
use crate::mirror::Mirror;

fn plain(shown: impl Debug) -> String {
    ["Bridge", "Lineage", "Preview", "Thread"]
        .iter()
        .fold(format!("{shown:?}"), |shown, prefix| {
            shown.replace(prefix, "")
        })
        .replace("links: Some([])", "links: []")
        .replace("issues: Some([])", "issues: []")
}

fn same(bridge: impl Debug, core: impl Debug) {
    assert_eq!(plain(bridge), plain(core));
}

#[test]
fn a_thread_crosses_with_the_pull_requests_and_issues_linked_to_it() {
    let summary: ThreadSummary = serde_json::from_value(json!({
        "id": "t", "title": "Title", "updated_ms": 1, "branch": null, "worktree": null,
        "running": false, "archived": false, "visited_ms": null, "state": null,
        "placement": Placement::default(), "regenerating_title": false, "pull_request": null,
        "signals": Signals::default(), "earlier_providers": [], "reaches_lost": false,
        "links": [{
            "key": {"host": "github.com", "repository": "owner/repo", "number": 42},
            "source": "manual", "read": true, "watching": false,
            "pull_request": {"number": 42, "title": "Add\u{200b}it",
                "url": "https://example.invalid/42", "state": "open", "draft": false,
                "base": "main", "head": "feature", "author": null, "updated": "", "created": "",
                "checks_state": null, "review_decision": null, "repository": "owner/repo",
                "labels": [], "review_requested": false, "conflicting": false, "authored": false},
        }],
        "issues": [{
            "reference": {"project_id": "project-1", "tracker": "github", "host": "github.com",
                "scope": "owner/repo", "key": "7"},
            "source": "agent", "url": "https://example.invalid/7", "display_key": "#7",
            "title": "Fix\u{202e}it",
        }],
    }))
    .unwrap();
    let shown = convert::thread_summary(summary);
    let links = shown.links.unwrap();
    let [link] = links.as_slice() else {
        panic!("one link crosses")
    };
    assert_eq!(
        (
            link.key.host.as_str(),
            link.key.repository.as_str(),
            link.key.number
        ),
        ("github.com", "owner/repo", 42)
    );
    assert_eq!((link.source.as_str(), link.read), ("manual", true));
    assert_eq!(link.pull_request.title, "Add<U+200B>it");
    let issues = shown.issues.unwrap();
    let [issue] = issues.as_slice() else {
        panic!("one issue crosses")
    };
    assert_eq!(
        (
            issue.reference.project_id.as_str(),
            issue.reference.key.as_str()
        ),
        ("project-1", "7")
    );
    assert_eq!(
        (
            issue.source.as_str(),
            issue.display_key.as_str(),
            issue.title.as_str()
        ),
        ("agent", "#7", "Fix<U+202E>it")
    );
}

#[test]
fn a_thread_keeps_its_place_and_each_of_its_states() {
    let pulls = [
        (PullRequestState::Open, ChecksState::Passing),
        (PullRequestState::Draft, ChecksState::Failing),
        (PullRequestState::Merged, ChecksState::Running),
        (PullRequestState::Closed, ChecksState::None),
    ];
    let states = [
        ThreadState::PendingApproval,
        ThreadState::AwaitingInput,
        ThreadState::NeedsYou,
        ThreadState::SettingUp,
        ThreadState::Connecting,
        ThreadState::Working,
        ThreadState::Waiting,
        ThreadState::Limited,
        ThreadState::Failed,
        ThreadState::PlanReady,
        ThreadState::Completed,
    ];
    for (at, state) in states.into_iter().enumerate() {
        let (pull, checks) = pulls[at % pulls.len()];
        let summary = ThreadSummary {
            id: "t".into(),
            title: "Title".into(),
            updated_ms: Some(1),
            branch: Some("main".into()),
            worktree: Some("/work/app".into()),
            running: true,
            archived: false,
            visited_ms: Some(2),
            state: Some(state),
            placement: Placement {
                created_ms: Some(3),
                inbox_ms: Some(4),
                sent_ms: Some(5),
                working_since_ms: Some(6),
                settled_ms: Some(7),
                snoozed_until_ms: Some(8),
                raised_hand: true,
                active_order_key: "a1".into(),
                ordered: true,
                unsettled_ms: Some(9),
                snoozed_ms: Some(10),
                raised_ms: Some(11),
                ..Placement::default()
            },
            regenerating_title: true,
            pull_request: Some(ThreadPullRequest {
                number: 9,
                state: pull,
                checks,
            }),
            links: Vec::new(),
            issues: Vec::new(),
            signals: Signals {
                subagents: 2,
                terminals: 3,
                request: Some("request-1".into()),
                run: Some("run-1".into()),
                finished_ms: Some(12),
                auto_settle_off: true,
                ..Signals::default()
            },
            provider: Some("codex".into()),
            model: Some("gpt-6".into()),
            earlier_providers: vec!["claudeAgent".into()],
            reaches_lost: true,
        };
        let shown = convert::thread_summary(summary.clone());
        same(shown.clone(), summary.clone());
        for (action, undoable) in [
            (BridgeThreadUndo::Settle, Undoable::Settle),
            (BridgeThreadUndo::Snooze, Undoable::Snooze),
            (BridgeThreadUndo::Unpin, Undoable::Unpin),
        ] {
            let before = summary.placement.clone();
            assert_eq!(
                convert::thread_undo(action, shown.placement.clone()),
                ThreadChange::Undo {
                    action: undoable,
                    before
                }
            );
        }
    }
    for change in [
        BridgeThreadChange::Pin,
        BridgeThreadChange::Unpin,
        BridgeThreadChange::Settle,
        BridgeThreadChange::Unsettle,
        BridgeThreadChange::Unsnooze,
        BridgeThreadChange::MarkUnread,
        BridgeThreadChange::RegenerateTitle,
    ] {
        same(change, convert::thread_change(change));
    }
    for (change, core) in [
        (
            BridgeThreadChange::AutoSettle,
            ThreadChange::AutoSettle(true),
        ),
        (
            BridgeThreadChange::NeverAutoSettle,
            ThreadChange::AutoSettle(false),
        ),
        (
            BridgeThreadChange::TurnIntoProject,
            ThreadChange::TurnIntoProject,
        ),
    ] {
        assert_eq!(convert::thread_change(change), core);
    }
    for kind in [
        ItemKind::UserMessage,
        ItemKind::AssistantMessage,
        ItemKind::Reasoning,
        ItemKind::CommandExecution,
        ItemKind::FileChange,
        ItemKind::DynamicToolCall,
        ItemKind::Error,
        ItemKind::TaskList,
        ItemKind::ProposedPlan,
    ] {
        let shown = convert::transcript_item(ChatItem {
            id: ItemId(1),
            turn: TurnId(1),
            kind,
            detail: ItemDetail::None,
            text: String::new(),
            status: None,
            duration_ms: None,
            at_ms: None,
            attached: Default::default(),
            place: None,
        });
        same(shown.item.kind, kind);
    }
}

#[test]
fn a_lineage_keeps_each_relation_group_and_count() {
    let row = |relation, group| LineageRow {
        thread: "t".into(),
        relation,
        group,
        title: "Run tests".into(),
        status: Some("running".into()),
        status_label: "Running".into(),
        failed: false,
        started_ms: Some(5),
        ended_ms: None,
        merge_target: false,
        stop_subagent: Some("sub-1".into()),
    };
    let lineage = Lineage {
        rows: vec![
            row(Relation::ContextTransfer, Group::Related),
            row(Relation::Subagent, Group::Active),
            row(Relation::ParentAgent, Group::Previous),
            row(Relation::Fork, Group::SideChats),
            row(Relation::ParentThread, Group::Related),
            row(Relation::SideChat, Group::SideChats),
        ],
        running: 2,
        side_chats_running: 1,
        can_disconnect: true,
        merge_target_title: Some("Main".into()),
        merge_ready: false,
        can_merge: true,
        subagents: [
            SubagentState::Queued,
            SubagentState::Running,
            SubagentState::Waiting,
            SubagentState::Done,
            SubagentState::Failed,
            SubagentState::Stopped,
            SubagentState::Idle,
        ]
        .map(|state| SubagentRow {
            key: "thread:t".into(),
            depth: 1,
            thread: Some("t".into()),
            title: "Scout".into(),
            state,
            ask: Some(SubagentAsk::Input),
            children: 2,
            workflow: true,
            phase: Some("Find".into()),
            cached: true,
            place: Some("studio".into()),
            place_environment: Some("studio-id".into()),
            place_thread: Some("far".into()),
            model: Some("claude-opus-5-5".into()),
            branch: Some("scout".into()),
            detail: Some("Reading".into()),
            started_ms: Some(5),
            ended_ms: Some(6),
            updated_ms: Some(7),
            stop: Some("sub-1".into()),
        })
        .into(),
    };
    let shown = convert::lineage(lineage.clone());
    assert_eq!(shown.rows[0].thread_id, "t");
    let shown = format!("{shown:?}").replace("thread_id", "thread");
    let kept = format!("{lineage:?}");
    assert_eq!(
        shown
            .replace("BridgeLineageRow", "LineageRow")
            .replace("BridgeSubagent", "SubagentRow"),
        kept.replace("Lineage {", "BridgeLineage {")
    );
}

#[test]
fn a_host_keeps_its_repositories_scripts_load_and_usage_limits() {
    let repository = Repository {
        name: "app".into(),
        repository_path: "/work/app".into(),
        cwd: "/work/app/src".into(),
        branch: Some("main".into()),
        is_repository: true,
        changed_files: 3,
        insertions: 10,
        deletions: 2,
        pull_request: Some(42),
    };
    let repositories = vec![repository];
    same(convert::repositories(repositories.clone()), repositories);
    let scripts = vec![ProjectScript {
        id: "dev".into(),
        name: "Dev".into(),
        icon: "play".into(),
        command: "npm run dev".into(),
    }];
    same(convert::project_scripts(scripts.clone()), scripts);
    let load = HostResources {
        cpu_utilization: Some(0.5),
        cpu_count: 8,
        available_memory_bytes: 1024,
        total_memory_bytes: 4096,
        disk_free_bytes: None,
        disk_total_bytes: Some(9),
    };
    same(convert::host_resources(load.clone()), load);
    let window = |pace| UsageWindow {
        id: "primary".into(),
        kind: "session".into(),
        used_percent: 40.0,
        duration_mins: Some(300),
        window_end_ms: Some(2_000),
        label: "5h".into(),
        remaining_percent: 60,
        resets_at_ms: Some(2_000),
        pace: Some(pace),
        window_left_percent: Some(40),
    };
    let limits = UsageLimits {
        notice: None,
        needs_access: true,
        windows: [Pace::Ahead, Pace::On, Pace::Under].map(window).to_vec(),
    };
    same(convert::usage_limits(limits.clone()), limits);
    for status in [
        GitHubStatus::SignedOut,
        GitHubStatus::CliMissing,
        GitHubStatus::Unknown,
    ] {
        let shown: BridgeGitHubStatus = status.clone().mirror();
        same(shown.state, status);
        assert_eq!(shown.login, None);
    }
}

#[test]
fn a_usage_summary_keeps_its_counts_and_writes_out_hidden_characters() {
    let summary = |provider: &str, model: &str, problem: &str| UsageSummary {
        read_at_ms: 9,
        buckets: vec![UsageBucket {
            day: "2026-12-08".into(),
            hour_start: Some("2026-12-08T09:00:00.000Z".into()),
            provider: provider.into(),
            model: model.into(),
            source_path: Some("/home/\u{fe0f}p".into()),
            split: TokenSplit {
                uncached: 10,
                cached: 20,
                cache_creation: 5,
                output: 100,
            },
            reasoning: 4,
            cost_usd: 1.5,
            cache_savings_usd: 0.25,
            category_cost: Some(CategoryCost {
                input: 0.5,
                cache_read: 0.25,
                cache_write: 0.25,
                output: 0.5,
            }),
            fast_cost_usd: 0.5,
            ultrafast_cost_usd: 0.25,
            speed_premium_usd: 0.125,
            records: 3,
            unpriced_records: 1,
            unpriced_tokens: Some(7),
        }],
        sources: vec![UsageSource {
            host_id: "laptop".into(),
            provider: provider.into(),
            home_path: "/home/\u{fe0f}p".into(),
            volume_id: "v1".into(),
            physical_source_id: Some("disk:1".into()),
            status: "failed".into(),
            malformed_records: 2,
            distinct_sessions: 6,
            message: Some(problem.into()),
            refreshing: true,
        }],
        pricing_source: Some("LiteLLM".into()),
        priced_at_ms: Some(1_000),
        chatgpt_sharing: true,
        access_requests: vec![UsageAccessRequest {
            instance: "claude\u{200b}work".into(),
            driver: provider.into(),
            name: Some(model.into()),
        }],
        access_problem: Some(problem.into()),
    };
    let shown: BridgeUsageSummary =
        summary("cl\u{200b}i", "op\u{202e}us", "No\u{202e} file").mirror();
    let asked = &shown.access_requests[0];
    assert_eq!(
        (asked.instance.as_str(), asked.name.as_deref()),
        ("claude\u{200b}work", Some("op<U+202E>us")),
        "the answer goes to the instance T3 named"
    );
    assert!(!format!("{asked:?}").contains("us"));
    let step = |name: &str| WorkflowStepEntry {
        name: name.into(),
        kind: "ask".into(),
        status: "queued".into(),
        attempts: 2,
        detail: None,
        ahead: Some(3),
    };
    let queued: BridgeWorkflowStep = step("re\u{200b}view").mirror();
    let written = format!("{:?}", step("re<U+200B>view"));
    assert_eq!(
        format!("{queued:?}"),
        written.replace("WorkflowStepEntry", "BridgeWorkflowStep")
    );
    let written_out = format!("shown_path: {:?}, ", "/home/<U+FE0F>p");
    assert_eq!(
        plain(shown).replace(&written_out, ""),
        plain(summary("cl<U+200B>i", "op<U+202E>us", "No<U+202E> file")),
        "a path stays as T3 sent it and is written out only beside it"
    );
}

#[test]
fn account_names_and_prices_stay_out_of_the_bridges_debug_output() {
    let shown: BridgeProviderLimits = ProviderLimits {
        provider: "Work Codex".into(),
        limits: UsageLimits::default(),
        account: LimitsAccount {
            instance: "codex_work".into(),
            driver: "codex".into(),
            name: Some("Work Codex".into()),
            email: Some("person@example.com".into()),
            credential_fingerprint: Some("secret-print".into()),
            ..Default::default()
        },
        source: Some(LimitSource {
            label: "Team hub".into(),
            endpoint: Some("https://hub.example/v1".into()),
            ..Default::default()
        }),
    }
    .mirror();
    let account = shown.account.as_ref().expect("the account");
    assert_eq!(account.email.as_deref(), Some("person@example.com"));
    let source = shown.source.as_ref().expect("the source");
    assert_eq!(source.label, "Team hub");
    let saved: BridgeSavedLimitSource = SavedLimitSource {
        url: "https://hub.example/v1".into(),
        ..Default::default()
    }
    .mirror();
    let logged = format!("{shown:?} {account:?} {source:?} {saved:?}");
    for private in [
        "person@example.com",
        "Work Codex",
        "secret-print",
        "Team hub",
        "hub.example",
    ] {
        assert!(!logged.contains(private), "{private} is in {logged}");
    }

    let price = BridgeModelPrice {
        model: "gpt".into(),
        input: 1.25,
        output: 10.0,
        cache_read: Some(0.625),
        cache_write: Some(3.75),
    };
    let changes = BridgeUsagePriceChanges {
        prices: vec![price.clone()],
        removed_prices: vec!["old".into()],
        aliases: vec![BridgeModelAlias {
            model: "fable".into(),
            counted_as: "gpt".into(),
        }],
        removed_aliases: vec!["gone".into()],
    };
    let logged = format!("{changes:?}");
    for amount in ["1.25", "10.0", "0.625", "3.75"] {
        assert!(!logged.contains(amount), "{amount} is in {logged}");
    }
    assert_eq!(
        changes.changes(),
        [
            UsagePriceChange::Price(ModelPrice {
                model: "gpt".into(),
                input: 1.25,
                output: 10.0,
                cache_read: Some(0.625),
                cache_write: Some(3.75),
            }),
            UsagePriceChange::RemovePrice("old".into()),
            UsagePriceChange::Alias(ModelAlias {
                model: "fable".into(),
                counted_as: "gpt".into(),
            }),
            UsagePriceChange::RemoveAlias("gone".into()),
        ]
    );
}

#[test]
fn an_annotation_reaches_the_host_with_its_whole_payload() {
    let annotation = BridgePreviewAnnotation {
        page_url: "http://localhost:3000/".into(),
        page_title: Some("Home".into()),
        comment: "Make this larger.".into(),
        elements: vec![BridgePreviewElement {
            id: "element-1".into(),
            selector: Some("h1".into()),
            tag_name: "h1".into(),
            html_preview: "<h1>Hi</h1>".into(),
            styles: "color: red".into(),
            rect: BridgePreviewRect {
                x: 1.0,
                y: 2.0,
                width: 100.0,
                height: 40.0,
            },
        }],
        region_count: 2,
        stroke_count: 3,
        screenshot: Some("annotation-1.png".into()),
        style_changes: vec![BridgeStyleChange {
            target_id: "element-1".into(),
            selector: Some("h1".into()),
            property: "color".into(),
            previous_value: "red".into(),
            value: "blue".into(),
        }],
    };
    same(annotation.clone(), PreviewAnnotation::from(annotation));
}

#[test]
fn a_failed_browser_tab_keeps_its_failure_history_and_size() {
    let size = BrowserViewport::Preset {
        width: 390,
        height: 844,
        preset: "iphone-12-pro".into(),
    };
    let tab: BridgeServerBrowserTab = Mirror::mirror(ServerBrowserTab {
        tab: "tab-1".into(),
        url: Some("http://localhost:3000/".into()),
        title: Some("Dev".into()),
        state: ServerBrowserTabState::Failed {
            code: -105,
            description: "Name not resolved".into(),
            download: Some(BrowserDownload {
                id: "d1".into(),
                name: "a\u{202e}b.pdf".into(),
            }),
        },
        opener: Some("tab-0".into()),
        can_go_back: true,
        can_go_forward: false,
        agent: true,
        reveal: Some("reveal-1".into()),
        reveal_force: true,
        hidden: false,
        viewport: Some(size.clone()),
        color_scheme: Some("dark".into()),
        zoom_factor: Some(1.5),
    });
    assert_eq!(tab.state, BridgeServerBrowserTabState::Failed);
    let failure = (tab.failure_code, tab.failure.as_deref());
    assert_eq!(failure, (Some(-105), Some("Name not resolved")));
    let file = tab.download.unwrap();
    assert_eq!((&*file.id, &*file.name), ("d1", "a<U+202E>b.pdf"));
    assert_eq!(tab.opener.as_deref(), Some("tab-0"));
    assert_eq!(
        [
            tab.can_go_back,
            tab.can_go_forward,
            tab.agent,
            tab.reveal_force,
            tab.hidden
        ],
        [true, false, true, true, false]
    );
    assert_eq!(tab.reveal.as_deref(), Some("reveal-1"));
    assert_eq!(tab.viewport.unwrap().to_core(), Ok(size));
    let look = (tab.color_scheme.as_deref(), tab.zoom_factor);
    assert_eq!(look, (Some("dark"), Some(1.5)));
}

#[test]
fn a_count_dart_cannot_hold_stays_absent() {
    let over = Some(u64::MAX);
    let refs: BridgeRefs = Mirror::mirror(Refs {
        refs: Vec::new(),
        next: over,
        total: 1,
    });
    let branches: BridgeRemoteBranches = Mirror::mirror(RemoteBranches {
        branches: Vec::new(),
        next: over,
        total: 1,
        problems: Vec::new(),
        reason: None,
    });
    assert_eq!((refs.next, branches.next), (None, None));
    let linked: BridgeIssueLinkedPullRequest = Mirror::mirror(IssueLinkedPullRequest {
        repository: "o/r".into(),
        number: u64::MAX,
        title: "Fix".into(),
        url: String::new(),
        state: "open".into(),
        draft: false,
        closes: true,
    });
    assert_eq!(linked.number, 0);
    let change: BridgeAgentChange = Mirror::mirror(AgentChange {
        id: 1,
        thread: "t".into(),
        turn: over,
        kind: AgentChangeKind::Name,
        before: None,
        after: None,
        routine: None,
        created_ms: 1,
        undone: false,
        held: false,
    });
    let agent: BridgeAgent = Mirror::mirror(Agent {
        id: "scribe".into(),
        name: "scribe".into(),
        title: "Scribe".into(),
        icon: String::new(),
        named: true,
        root: "/work".into(),
        model: ModelChoice {
            instance: "i".into(),
            model: "m".into(),
            options: Vec::new(),
        },
        permissions: Permissions::FullAccess,
        memory: "/memory".into(),
        request: None,
        thread: "t".into(),
        previous: None,
        generation: 1,
        next_run_ms: over,
        threads: Vec::new(),
        set: None,
    });
    assert_eq!((change.turn, agent.next_run_ms), (None, None));
}
