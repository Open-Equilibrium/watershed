use std::fmt::Debug;

use meta_harness_core::{
    Agent, AgentChange, AgentChangeKind, AgentChangeOutcome, BrowserDownload, BrowserViewport,
    CategoryCost, ChatItem, ChecksState, GitHubStatus, HostResources, ItemDetail, ItemId, ItemKind,
    LimitSource, LimitsAccount, Lineage, LineageGroup, LineageRelation, LineageRow, ModelChoice,
    Pace, Permissions, Placement, ProjectScript, ProviderLimits, PullRequestState, Refs,
    RemoteBranches, Repository, SavedLimitSource, ServerBrowserTab, ServerBrowserTabState, Signals,
    SubagentAsk, SubagentRow, SubagentState, ThreadAgent, ThreadChange, ThreadPullRequest,
    ThreadState, ThreadSummary, TokenSplit, TurnId, Undoable, UsageAccessRequest, UsageBucket,
    UsageLimits, UsageSource, UsageSummary, UsageWindow, WorkflowStepEntry,
};
use serde_json::json;

use crate::api::agents::{BridgeAgent, BridgeAgentChange};
use crate::api::browser::{BridgeServerBrowserTab, BridgeServerBrowserTabState};
use crate::api::git::{BridgeRefs, BridgeRemoteBranches};
use crate::api::github::BridgeGitHubStatus;
use crate::api::session::{BridgeThreadChange, BridgeThreadUndo};
use crate::api::usage::{BridgeProviderLimits, BridgeUsageSummary};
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
        "agent": null,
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
    assert_eq!(link.pull_request.title.spelled(), "Add<U+200B>it");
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
            issue.display_key.spelled(),
            issue.title.spelled()
        ),
        ("agent", "#7".to_owned(), "Fix<U+202E>it".to_owned())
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
            agent: Some(ThreadAgent {
                id: "agent-1".into(),
                title: "Scribe".into(),
                current: true,
            }),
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
    let negative = Some(u64::MAX);
    let undone = Placement {
        created_ms: negative,
        inbox_ms: negative,
        sent_ms: negative,
        working_since_ms: negative,
        settled_ms: negative,
        snoozed_until_ms: negative,
        unsettled_ms: negative,
        snoozed_ms: negative,
        raised_ms: negative,
        ..Placement::default()
    };
    assert_eq!(
        convert::thread_undo(BridgeThreadUndo::Settle, undone),
        ThreadChange::Undo {
            action: Undoable::Settle,
            before: Placement::default(),
        }
    );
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
fn a_lineage_crosses_whole_with_its_hidden_characters_spelled_out() {
    let row = LineageRow {
        thread: "t".into(),
        relation: LineageRelation::Subagent,
        group: LineageGroup::Active,
        title: "Run\u{200b}".into(),
        status: Some("run\u{200b}".into()),
        status_label: "Running".into(),
        failed: false,
        started_ms: Some(5),
        ended_ms: None,
        merge_target: false,
        stop_subagent: Some("sub-1".into()),
    };
    let agent = SubagentRow {
        key: "thread:t".into(),
        depth: 1,
        thread: Some("t".into()),
        title: "Sc\u{200b}".into(),
        state: SubagentState::Idle,
        ask: Some(SubagentAsk::Input),
        children: 2,
        workflow: true,
        phase: Some("Fi\u{200b}".into()),
        cached: true,
        place: Some("st\u{200b}".into()),
        place_environment: Some("studio-id".into()),
        place_thread: Some("far".into()),
        model: Some("op\u{200b}".into()),
        branch: Some("sc\u{200b}".into()),
        detail: Some("Re\u{200b}".into()),
        started_ms: Some(5),
        ended_ms: Some(6),
        updated_ms: Some(7),
        stop: Some("sub-1".into()),
    };
    let shown = |text: &str| format!("{text}<U+200B>");
    assert_wire!(
        row.clone(),
        "t".to_owned(),
        LineageRelation::Subagent,
        LineageGroup::Active,
        shown("Run"),
        Some(shown("run")),
        "Running".to_owned(),
        false,
        Some(5_u64),
        None::<u64>,
        false,
        Some("sub-1".to_owned()),
    );
    assert_wire!(
        agent.clone(),
        "thread:t".to_owned(),
        1_u32,
        Some("t".to_owned()),
        shown("Sc"),
        SubagentState::Idle,
        Some(SubagentAsk::Input),
        2_u64,
        true,
        Some(shown("Fi")),
        true,
        Some(shown("st")),
        Some("studio-id".to_owned()),
        Some("far".to_owned()),
        Some(shown("op")),
        Some(shown("sc")),
        Some(shown("Re")),
        Some(5_u64),
        Some(6_u64),
        Some(7_u64),
        Some("sub-1".to_owned()),
    );
    let lineage = Lineage {
        rows: vec![row.clone()],
        running: 2,
        side_chats_running: 1,
        can_disconnect: true,
        merge_target_title: Some("Main\u{200b}".into()),
        merge_ready: false,
        can_merge: true,
        subagents: vec![agent.clone()],
    };
    assert_wire!(
        lineage,
        vec![row],
        2_u64,
        1_u64,
        true,
        Some(shown("Main")),
        false,
        true,
        vec![agent],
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
    assert_wire!(
        repository,
        "app".to_owned(),
        "/work/app".to_owned(),
        "/work/app/src".to_owned(),
        Some("main".to_owned()),
        true,
        3_u32,
        10_u32,
        2_u32,
        Some(42_u64)
    );
    let script = ProjectScript {
        id: "dev".into(),
        name: "Dev".into(),
        icon: "play".into(),
        command: "npm run dev".into(),
    };
    assert_wire!(
        script,
        "dev".to_owned(),
        "Dev".to_owned(),
        "play".to_owned(),
        "npm run dev".to_owned()
    );
    let load = HostResources {
        cpu_utilization: Some(0.5),
        cpu_count: 8,
        available_memory_bytes: 1024,
        total_memory_bytes: 4096,
        disk_free_bytes: None,
        disk_total_bytes: Some(9),
    };
    assert_wire!(
        load,
        Some(0.5_f64),
        8_u64,
        1024_u64,
        4096_u64,
        None::<u64>,
        Some(9_u64)
    );
    let window = UsageWindow {
        id: "primary".into(),
        kind: "session".into(),
        used_percent: 40.0,
        duration_mins: Some(300),
        window_end_ms: Some(2_000),
        label: "5\u{200b}h".into(),
        remaining_percent: 60,
        resets_at_ms: Some(2_001),
        pace: Some(Pace::Ahead),
        window_left_percent: Some(41),
    };
    assert_wire!(
        window,
        "primary".to_owned(),
        "session".to_owned(),
        40.0_f64,
        Some(300_u64),
        Some(2_000_u64),
        "5<U+200B>h".to_owned(),
        60_i64,
        Some(2_001_u64),
        Some(Pace::Ahead),
        Some(41_i64)
    );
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
fn a_queued_workflow_step_shows_its_name_and_keeps_its_place() {
    let step = WorkflowStepEntry {
        name: "re\u{200b}view".into(),
        kind: "ask".into(),
        status: "queued".into(),
        attempts: 2,
        detail: None,
        ahead: Some(3),
    };
    assert_wire!(
        step,
        "re<U+200B>view".to_owned(),
        "ask".to_owned(),
        "queued".to_owned(),
        2_u32,
        None::<String>,
        Some(3_u32)
    );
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
        prices_stale: true,
        chatgpt_sharing: true,
        access_requests: vec![UsageAccessRequest {
            instance: "claude\u{200b}work".into(),
            driver: provider.into(),
            name: Some(model.into()),
        }],
        access_problem: Some(problem.into()),
    };
    let input = summary("cl\u{200b}i", "op\u{202e}us", "No\u{202e} file");
    let mut kept = summary("cl<U+200B>i", "op<U+202E>us", "No<U+202E> file");
    kept.buckets.clone_from(&input.buckets);
    kept.access_requests.clone_from(&input.access_requests);
    let shown: BridgeUsageSummary = input.mirror();
    let asked = &shown.access_requests[0];
    assert!(!format!("{asked:?}").contains("us"));
    assert_wire!(
        asked.clone(),
        "claude\u{200b}work".to_owned(),
        "cl<U+200B>i".to_owned(),
        Some("op<U+202E>us".to_owned())
    );
    let written_out = format!("shown_path: {:?}, ", "/home/<U+FE0F>p");
    let bucket = &shown.buckets[0];
    assert_wire!(bucket.provider.clone(), "cl<U+200B>i".to_owned());
    assert_wire!(bucket.model.clone(), "op<U+202E>us".to_owned());
    assert_eq!(
        plain(shown).replace(&written_out, ""),
        plain(kept),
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
    let saved = SavedLimitSource {
        url: "https://hub.example/v1".into(),
        ..Default::default()
    };
    let logged = format!("{shown:?} {source:?} {saved:?}");
    for private in [
        "person@example.com",
        "Work Codex",
        "secret-print",
        "Team hub",
        "hub.example",
    ] {
        assert!(!logged.contains(private), "{private} is in {logged}");
    }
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
    let change: BridgeAgentChange = Mirror::mirror(AgentChange {
        id: 1,
        thread: "t".into(),
        turn: over,
        kind: AgentChangeKind::Name,
        before: None,
        after: None,
        routine: None,
        created_ms: 1,
        undone: true,
        outcome: Some(AgentChangeOutcome::Dismissed),
        held: false,
        outside_liquid: true,
        shown_in: "next".into(),
        applies: true,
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
        elsewhere: None,
    });
    assert_eq!((change.turn, agent.next_run_ms), (None, None));
    assert!(change.outside_liquid && change.applies);
    assert_eq!(change.outcome, Some(AgentChangeOutcome::Dismissed));
    assert_eq!((&*change.thread, &*change.shown_in), ("t", "next"));
    assert_eq!(change.created_ms, 1);
}
