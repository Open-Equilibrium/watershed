use meta_harness_core::{
    Attachment, AttachmentKind, Automation, BrowserViewItem, BrowserViewport, Change, Delivery,
    Difference, Direction, GitHubRepository, GitHubRepositoryLookup, GitHubStatus, Handoff,
    HostNotices, HostPressure, HostSettingsPatch, IssueAbilities, IssueCandidates, IssueDetail,
    IssueLinkedPullRequest, IssueRef, IssueSummary, LabelCandidate, LocalServer, MacMemory,
    PressureAgent, PressureKind, PressureWarning, ProviderLabel, PullRequestStack, Reaction,
    Retention, ReviewComment, ReviewerCandidate, RunStatus, Schedule, ScheduleKind, SettleAfter,
    SnoozeDay, SnoozePreset, StackHeads, StackLayer, TerminalEvent, ThreadChange, UsageLimits,
    WorkflowChoice, WorkflowFile, WorkflowProblem, WorkflowQuestion, WorkflowRunSummary,
};

use crate::api::attachments::{BridgeAttachment, BridgeAttachmentKind};
use crate::api::browser::{
    BridgeBrowserViewKind, BridgeBrowserViewport, BridgeBrowserViewportKind,
};
use crate::api::details::{BridgeDelivery, BridgeRunStatus, BridgeScheduleKind};
use crate::api::git::{
    BridgeIssueCandidates, BridgeIssueDetail, BridgeLabelCandidates, BridgeReviewerCandidates,
    BridgeStackHead, BridgeStackHeads,
};
use crate::api::github::BridgeGitHubStatus;
use crate::api::handoff::{BridgeHandoffState, handoff_of, unchanged};
use crate::api::host_notices::BridgeHostNotices;
use crate::api::host_settings::{BridgeHostSettingsPatch, BridgeRetention, BridgeSnoozePreset};
use crate::api::session::{BridgeReviewComment, issue_link, run};
use crate::api::terminal::{BridgeTerminalEvent, BridgeTerminalKind};
use crate::api::workflows::{BridgeWorkflowFile, BridgeWorkflowQuestion};
use crate::convert;
use crate::mirror::Mirror;
use crate::mirror::browser::view_item;

fn issue() -> IssueSummary {
    IssueSummary {
        reference: IssueRef {
            project_id: "p".into(),
            tracker: "github".into(),
            host: "github.com".into(),
            scope: "o/r".into(),
            key: "7".into(),
        },
        project_title: "repo".into(),
        display_key: "#7".into(),
        title: "Love\u{200b} it \u{2764}\u{fe0f}".into(),
        url: "https://github.com/o/r/issues/7".into(),
        state: "open".into(),
        state_name: "Open".into(),
        author: Some("oc\u{200b}to".into()),
        created: "2026-11-15T09:00:00.000Z".into(),
        updated: "2026-11-16T10:00:00.000Z".into(),
        closed: None,
        labels: vec!["good \u{200d} first".into()],
        assignees: vec!["ana".into()],
        comments: 3,
    }
}

#[test]
fn an_issue_shows_hidden_characters_written_out_and_keeps_its_raw_text_for_edits() {
    let reaction = Reaction {
        content: "heart".into(),
        count: 2,
        actors: vec!["ana".into(), "b\u{202e}o".into()],
        mine: true,
    };
    let detail: BridgeIssueDetail = Mirror::mirror(IssueDetail {
        summary: issue(),
        body: issue().title.to_string(),
        reactions: Some(vec![reaction]),
        comments: Vec::new(),
        comments_cursor: None,
        comments_unavailable: false,
        comment_audiences: true,
        events: Vec::new(),
        linked: vec![IssueLinkedPullRequest {
            repository: "o/r".into(),
            number: i64::MAX as u64,
            title: "Fi\u{200b}x".into(),
            url: String::new(),
            state: "open".into(),
            draft: false,
            closes: true,
        }],
        states: vec!["Won\u{200d}t fix".into()],
        can: IssueAbilities::default(),
    });
    let shown = "Love<U+200B> it \u{2764}<U+FE0F>";
    assert_eq!(
        (detail.summary.title.spelled(), &*detail.body),
        (shown.to_owned(), shown)
    );
    assert_eq!(
        (&detail.raw_title, &detail.raw_body),
        (&issue().title.to_string(), &issue().title.to_string())
    );
    assert_wire!(
        detail.summary,
        issue().reference,
        "repo".to_owned(),
        "#7".to_owned(),
        shown.to_owned(),
        "https://github.com/o/r/issues/7".to_owned(),
        "open".to_owned(),
        "Open".to_owned(),
        Some("oc<U+200B>to".to_owned()),
        "2026-11-15T09:00:00.000Z".to_owned(),
        "2026-11-16T10:00:00.000Z".to_owned(),
        None::<String>,
        vec!["good <U+200D> first".to_owned()],
        vec!["ana".to_owned()],
        3_u32
    );
    assert_wire!(
        detail.reactions,
        true,
        1_i32,
        "heart".to_owned(),
        2_u32,
        vec!["ana".to_owned(), "b<U+202E>o".to_owned()],
        true
    );
    assert_wire!(
        detail.linked,
        1_i32,
        "o/r".to_owned(),
        i64::MAX as u64,
        "Fi<U+200B>x".to_owned(),
        String::new(),
        "open".to_owned(),
        false,
        true
    );
    let label = &detail.labels[0];
    assert_eq!(
        (&*label.value, &*label.shown),
        ("good \u{200d} first", "good <U+200D> first")
    );
    assert_eq!(detail.states[0].value, "Won\u{200d}t fix");

    let found: BridgeIssueCandidates = Mirror::mirror(IssueCandidates {
        labels: Vec::new(),
        assignees: vec![("MDQ6VXNlcjE=".into(), "ana".into())],
        truncated: false,
    });
    assert_eq!(found.assignees[0].value, "ana", "the login the issue holds");

    let reference: IssueRef = issue().reference.mirror();
    let address = "https://github.com/o/r/issues/7<U+200B>";
    let link = issue_link(reference, address, "#7<U+200B>", "Crash".into());
    let ThreadChange::LinkIssue {
        url, display_key, ..
    } = link
    else {
        panic!("not a link: {link:?}");
    };
    assert_eq!(url, "https://github.com/o/r/issues/7\u{200b}");
    assert_eq!(display_key, "#7\u{200b}");
}

#[test]
fn names_from_a_host_show_hidden_characters_written_out() {
    let login = GitHubStatus::SignedIn {
        login: "oc\u{200b}to".into(),
    };
    let login: BridgeGitHubStatus = login.mirror();
    assert_eq!(login.login.as_deref(), Some("oc<U+200B>to"));
    let found = GitHubRepositoryLookup {
        repository: Some(GitHubRepository {
            name_with_owner: "cli/\u{200b}cli".into(),
            url: "https://github.com/cli/cli".into(),
            ssh_url: "git@github.com:cli/cli.git".into(),
            renamed: true,
        }),
        reason: None,
        detail: Some("gone\u{202e}".into()),
    };
    assert_wire!(
        found,
        true,
        "cli/<U+200B>cli".to_owned(),
        "https://github.com/cli/cli".to_owned(),
        "git@github.com:cli/cli.git".to_owned(),
        true,
        false,
        Some("gone<U+202E>".to_owned())
    );
    let server = convert::local_servers(vec![LocalServer {
        host: "local\u{202e}host".into(),
        port: 5173,
        url: "http://localhost:5173/".into(),
        process: Some("vi\u{200b}te".into()),
        pid: Some(4242),
        terminal: true,
    }]);
    let shown = (&*server[0].host, server[0].process.as_deref());
    assert_eq!(shown, ("local<U+202E>host", Some("vi<U+200B>te")));
    assert_eq!((server[0].port, server[0].pid), (5173, Some(4242)));
    let routine = convert::automations(vec![Automation {
        id: "task-1".into(),
        created_at: "2026-01-01T00:00:00.000Z".into(),
        title: "Nightly\u{202e}check".into(),
        schedule: Schedule {
            kind: ScheduleKind::FixedTime,
            every_ms: None,
            time_of_day: Some("09:30".into()),
            weekdays: vec![1, 3],
            run_at: None,
        },
        enabled: false,
        runtime_mode: "approval-required".into(),
        next_run_ms: Some(1_000),
        last_run: RunStatus::Failed,
        blocked_by_policy: Some("Off\u{202e} by policy".into()),
        delivery: Some(Delivery::SteerOrStart),
    }]);
    let routine = &routine[0];
    assert_eq!(routine.delivery, Some(BridgeDelivery::SteerOrStart));
    let blocked = routine.blocked_by_policy.as_deref();
    assert_eq!(routine.next_run_ms, Some(1_000));
    assert_eq!(routine.created_at, "2026-01-01T00:00:00.000Z");
    assert_eq!(routine.last_run, BridgeRunStatus::Failed);
    let kept = (
        routine.schedule.kind,
        routine.schedule.time_of_day.as_deref(),
    );
    assert_eq!(kept, (BridgeScheduleKind::FixedTime, Some("09:30")));
    let shown = (&*routine.title, blocked);
    assert_eq!(
        shown,
        ("Nightly<U+202E>check", Some("Off<U+202E> by policy"))
    );
    assert_eq!(routine.schedule.weekdays, [1, 3]);
    for needs_access in [false, true] {
        let limits = convert::usage_limits(UsageLimits {
            notice: Some("Token\u{202e} expired".into()),
            needs_access,
            windows: Vec::new(),
        });
        assert_eq!(
            (limits.notice.as_deref(), limits.needs_access),
            (Some("Token<U+202E> expired"), needs_access)
        );
    }
}

#[test]
fn a_workflow_keeps_the_raw_ids_it_is_answered_and_saved_with() {
    let run = WorkflowRunSummary {
        run_id: "run\u{200b}1".into(),
        workflow: "triage".into(),
        title: "Triage\u{200b}login".into(),
        status: "paused".into(),
        detail: Some("Waiting\u{202e}for you".into()),
        started: "2026-12-06T09:00:00.000Z".into(),
        updated: "2026-12-06T09:30:00.000Z".into(),
        ended: None,
    };
    assert_wire!(
        run,
        "run\u{200b}1".to_owned(),
        "triage".to_owned(),
        "Triage<U+200B>login".to_owned(),
        "paused".to_owned(),
        Some("Waiting<U+202E>for you".to_owned()),
        "2026-12-06T09:00:00.000Z".to_owned(),
        "2026-12-06T09:30:00.000Z".to_owned(),
        None::<String>
    );
    let question: BridgeWorkflowQuestion = Mirror::mirror(WorkflowQuestion {
        run_id: "run\u{200b}1".into(),
        name: "approve\u{200b}".into(),
        title: "Ship\u{202e} it?".into(),
        choices: vec![WorkflowChoice {
            value: "no\u{200b}".into(),
            description: Some("Hold\u{200b} it".into()),
            require_reason: true,
        }],
        asked: "2026-12-06T09:00:00.000Z".into(),
    });
    assert_eq!(
        (&*question.name, &*question.title),
        ("approve\u{200b}", "Ship<U+202E> it?")
    );
    let choice = &question.choices[0];
    assert_eq!(
        (&*choice.value, &*choice.shown),
        ("no\u{200b}", "no<U+200B>")
    );
    assert_eq!(choice.description.as_deref(), Some("Hold<U+200B> it"));
    let file: BridgeWorkflowFile = Mirror::mirror(WorkflowFile {
        name: "ship\u{200b}.ts".into(),
        source: "export default 1;\u{200b}\n".into(),
        workflows: vec!["ship\u{200b}".into()],
        problems: vec![WorkflowProblem {
            message: "Bad\u{202e}".into(),
            line: Some(2),
        }],
    });
    assert_eq!(
        (&*file.name, &*file.shown_name),
        ("ship\u{200b}.ts", "ship<U+200B>.ts")
    );
    assert_eq!(file.source, "export default 1;\u{200b}\n");
    assert_eq!(file.problems[0].message.spelled(), "Bad<U+202E>");
    assert_eq!(file.workflows, ["ship<U+200B>"]);
}

#[test]
fn a_browser_view_takes_a_size_t3_can_hold_and_passes_frames_and_its_close_code() {
    let sized = |kind, width| BridgeBrowserViewport {
        kind,
        width,
        height: 600,
        preset: None,
    };
    let free = BrowserViewport::Freeform {
        width: 800,
        height: 600,
    };
    let freeform = BridgeBrowserViewportKind::Freeform;
    assert_eq!(sized(freeform, 800).to_core(), Ok(free));
    assert!(sized(freeform, 70_000).to_core().is_err());
    let nameless = sized(BridgeBrowserViewportKind::Preset, 800);
    assert!(nameless.to_core().is_err());

    let frame = view_item(BrowserViewItem::Frame("/9j/4A==".into())).unwrap();
    assert_eq!(frame.frame, [0xff, 0xd8, 0xff, 0xe0]);
    assert!(view_item(BrowserViewItem::Frame("not base64!".into())).is_err());
    let pointer = serde_json::json!({"type": "pointer", "x": 4});
    let message = view_item(BrowserViewItem::Message(pointer.clone())).unwrap();
    assert_eq!(message.message, pointer.to_string());
    let download =
        serde_json::json!({"type": "download", "id": "d1", "fileName": "a\u{202e}b.pdf"});
    let message = view_item(BrowserViewItem::Message(download)).unwrap();
    assert!(message.message.contains("a<U+202E>b.pdf"));
    let closed = BrowserViewItem::Closed {
        code: 4404,
        reason: "gone".into(),
    };
    let closed = view_item(closed).unwrap();
    assert_eq!(
        (closed.kind, closed.code, &*closed.message),
        (BridgeBrowserViewKind::Closed, 4404, "gone")
    );
}

#[test]
fn no_negative_count_reaches_a_host() {
    let file = Attachment::from(BridgeAttachment {
        kind: BridgeAttachmentKind::File,
        id: "att-2".into(),
        name: "notes.txt".into(),
        shown: "notes.txt".into(),
        mime_type: "text/plain".into(),
        size_bytes: -5,
    });
    assert_eq!((file.kind, file.size_bytes), (AttachmentKind::File, 0));
    let comment = ReviewComment::from(BridgeReviewComment {
        section_id: "s1".into(),
        section_title: "Diff".into(),
        file_path: "src/lib.rs".into(),
        start_index: -4,
        end_index: 12,
        range_label: "lines 1-12".into(),
        text: "Check this.".into(),
        diff: "+ one".into(),
        fence_language: Some("rust".into()),
    });
    assert_eq!((comment.start_index, comment.end_index), (0, 12));
    assert_eq!(comment.fence_language.as_deref(), Some("rust"));
}

#[test]
fn a_settings_patch_applies_only_the_fields_it_names() {
    let presets = [
        SnoozePreset::After { minutes: 10 },
        SnoozePreset::At {
            day: SnoozeDay::Monday,
            time: "09:00".into(),
        },
    ];
    let after = |retention: Retention| -> BridgeRetention { retention.mirror() };
    let shown = presets.clone().map(Mirror::<BridgeSnoozePreset>::mirror);
    let patch = HostSettingsPatch::from(BridgeHostSettingsPatch {
        settle_after_off: true,
        follow_templates: Some(false),
        snooze_presets: Some(shown.to_vec()),
        worktree_after: Some(after(Retention::Days(4))),
        worktree_settled_after: Some(after(Retention::Off)),
        ..Default::default()
    });
    let named = HostSettingsPatch {
        settle_after: Some(SettleAfter::Off),
        writing: meta_harness_core::WritingStylePatch {
            follow_templates: Some(false),
            ..Default::default()
        },
        snooze_presets: Some(presets.to_vec()),
        worktree_after: Some(Retention::Days(4)),
        worktree_settled_after: Some(Retention::Off),
        ..Default::default()
    };
    assert_eq!(patch, named);
    let timed = HostSettingsPatch::from(BridgeHostSettingsPatch {
        settle_after_days: Some(2),
        ..Default::default()
    });
    assert_eq!(timed.settle_after, Some(SettleAfter::Days(2)));
}

#[test]
fn a_change_set_that_moved_since_it_was_shown_is_refused() {
    let change = |direction| Difference {
        direction,
        change: Change::Instruction {
            name: "AGENTS.md".into(),
            text: Some("rules".into()),
        },
    };
    let shown = [change(Direction::Add)];
    assert_eq!(unchanged(&shown, &shown), Ok(()));
    for moved in [vec![], vec![change(Direction::Replace)]] {
        assert!(unchanged(&shown, &moved).is_err());
    }
}

#[test]
fn a_handoff_keeps_only_the_fields_of_its_own_state() {
    let id = || ("h1".to_owned(), "env".to_owned(), "studio".to_owned());
    let (handoff_id, environment_id, label) = id();
    let failed = handoff_of(Handoff::Failed {
        handoff_id,
        environment_id,
        label,
        last_error: "Add it there first".into(),
    });
    assert_eq!(failed.state, BridgeHandoffState::Failed);
    assert_eq!(failed.last_error.as_deref(), Some("Add it there first"));
    assert_eq!((failed.thread_id, failed.project_id), (None, None));
    let (handoff_id, environment_id, label) = id();
    let pending = handoff_of(Handoff::Pending {
        handoff_id,
        environment_id,
        label,
        project_id: Some("project-1".into()),
        accepted_at: Some("2026-12-07T10:00:00Z".into()),
    });
    assert_eq!(pending.state, BridgeHandoffState::Pending);
    assert_eq!(pending.project_id.as_deref(), Some("project-1"));
    assert_eq!(pending.accepted_at.as_deref(), Some("2026-12-07T10:00:00Z"));
    let (handoff_id, environment_id, label) = id();
    let departing = handoff_of(Handoff::Departing {
        handoff_id,
        environment_id,
        label,
        project_id: Some("project-1".into()),
    });
    assert_eq!(departing.state, BridgeHandoffState::Departing);
    assert_eq!(departing.project_id.as_deref(), Some("project-1"));
    let (handoff_id, environment_id, label) = id();
    let departed = handoff_of(Handoff::Departed {
        handoff_id,
        environment_id,
        label,
        thread_id: "thread-2".into(),
    });
    assert_eq!(departed.state, BridgeHandoffState::Departed);
    assert_eq!(departed.thread_id.as_deref(), Some("thread-2"));
}

#[test]
fn a_synchronous_call_returns_its_result_inside_either_tokio_runtime_flavor() {
    let build = |mut builder: tokio::runtime::Builder| builder.build().expect("runtime starts");
    let current = build(tokio::runtime::Builder::new_current_thread());
    assert_eq!(current.block_on(async { run(async { 7 }) }), 7);
    let mut multi = tokio::runtime::Builder::new_multi_thread();
    multi.worker_threads(1);
    assert_eq!(build(multi).block_on(async { run(async { 8 }) }), 8);
}

#[test]
fn a_terminal_event_carries_what_its_kind_has_and_leaves_the_rest_empty() {
    let shown = |event: TerminalEvent| -> BridgeTerminalEvent { event.mirror() };
    let empty = |kind| BridgeTerminalEvent {
        kind,
        text: String::new(),
        status: String::new(),
        history_sequence_state: None,
        cols: None,
        rows: None,
        exit_code: None,
        has_running_subprocess: false,
    };
    let snapshot = TerminalEvent::Snapshot {
        status: "running".into(),
        history: "$ ls".into(),
        history_sequence_state: Some(3),
        cols: Some(80),
        rows: Some(24),
    };
    let resumed = BridgeTerminalEvent {
        text: "$ ls".into(),
        status: "running".into(),
        history_sequence_state: Some(3),
        cols: Some(80),
        rows: Some(24),
        ..empty(BridgeTerminalKind::Snapshot)
    };
    assert_eq!(shown(snapshot), resumed);
    let data = "one".to_owned();
    assert_eq!(shown(TerminalEvent::Output { data }).text, "one");
    let message = "gone".to_owned();
    let error = shown(TerminalEvent::Error { message });
    assert_eq!(
        (error.kind, error.text.as_str()),
        (BridgeTerminalKind::Error, "gone")
    );
    let exited = shown(TerminalEvent::Exited { exit_code: Some(2) });
    assert_eq!(
        (exited.kind, exited.exit_code),
        (BridgeTerminalKind::Exited, Some(2))
    );
    let busy = shown(TerminalEvent::Activity {
        cols: None,
        rows: None,
        has_running_subprocess: true,
    });
    assert_eq!(busy.kind, BridgeTerminalKind::Activity);
    assert!(busy.has_running_subprocess);
    let closed = empty(BridgeTerminalKind::Closed);
    assert_eq!(shown(TerminalEvent::Closed), closed);
    let cleared = empty(BridgeTerminalKind::Cleared);
    assert_eq!(shown(TerminalEvent::Cleared), cleared);
}

#[test]
fn host_notices_keep_their_numbers_and_show_hidden_characters_written_out() {
    let notices: BridgeHostNotices = HostNotices {
        pressure: Some(HostPressure {
            warnings: vec![PressureWarning {
                kind: PressureKind::Io,
                since_ms: Some(5),
            }],
            disk_free_bytes: None,
            mac_memory: Some(MacMemory {
                agent_bytes: Some(7),
            }),
            by_cpu: true,
            agents: vec![PressureAgent {
                thread: Some("t1".to_owned()),
                agent: "Co\u{200b}dex".to_owned(),
                memory_bytes: 9,
                cpu_cores: Some(1.5),
            }],
        }),
        updates: Vec::new(),
        providers: vec![ProviderLabel {
            instance: "codex".to_owned(),
            driver: "codex".to_owned(),
            name: "Wo\u{200b}rk".into(),
            told_apart: true,
            models: Vec::new(),
        }],
    }
    .mirror();
    assert_wire!(
        notices.providers,
        1_i32,
        "codex".to_owned(),
        "codex".to_owned(),
        "Wo<U+200B>rk".to_owned(),
        true,
        0_i32
    );
    let pressure = notices.pressure.expect("the pressure");
    assert_eq!(pressure.warnings[0].kind, PressureKind::Io);
    assert_eq!(pressure.warnings[0].since_ms, Some(5));
    assert!(pressure.mac_memory);
    assert_eq!(pressure.mac_agent_bytes, Some(7));
    assert_eq!(pressure.agents[0].agent, "Co<U+200B>dex");
    assert_eq!(pressure.agents[0].memory_bytes, 9);
    assert!(pressure.by_cpu);
    assert_eq!(pressure.agents[0].cpu_cores, Some(1.5));
}

#[test]
fn what_a_pull_request_offers_to_choose_shows_hidden_characters_and_keeps_the_hosts_names() {
    let people: BridgeReviewerCandidates = Mirror::mirror((
        vec![ReviewerCandidate {
            id: "u1".into(),
            kind: "user".into(),
            login: "b\u{202e}o".into(),
            name: Some("Bo\u{200b}".into()),
            requested: true,
        }],
        true,
    ));
    let person = &people.candidates[0];
    assert_eq!(
        (person.reviewer.id.as_str(), person.requested),
        ("u1", true)
    );
    assert_eq!(person.login, "b<U+202E>o");
    assert_eq!(person.name.as_deref(), Some("Bo<U+200B>"));
    let labels: BridgeLabelCandidates = Mirror::mirror((
        vec![LabelCandidate {
            name: "bug\u{200b}".into(),
            color: None,
            description: Some("Broken\u{202e}".into()),
            applied: true,
        }],
        false,
    ));
    let label = &labels.candidates[0];
    assert_eq!(label.name, "bug\u{200b}", "the name the host knows");
    assert_eq!(label.shown, "bug<U+200B>");
    assert_eq!(label.description.as_deref(), Some("Broken<U+202E>"));
    let stack = PullRequestStack {
        number: 7,
        base: "ma\u{200b}in".into(),
        layers: vec![StackLayer {
            number: 41,
            title: Some("Fi\u{202e}rst".into()),
            head: "one".into(),
            head_sha: Some("aaa".into()),
            state: "open".into(),
            draft: false,
        }],
    };
    assert_wire!(
        stack,
        7_u64,
        "ma<U+200B>in".to_owned(),
        1_i32,
        41_u64,
        Some("Fi<U+202E>rst".to_owned()),
        "one".to_owned(),
        Some("aaa".to_owned()),
        "open".to_owned(),
        false
    );
    let heads: StackHeads = Mirror::mirror(BridgeStackHeads {
        number: 7,
        heads: vec![BridgeStackHead {
            number: 41,
            head_sha: "aaa".into(),
        }],
    });
    assert_eq!(
        (heads.number, heads.heads),
        (7, vec![(41, "aaa".to_owned())])
    );
}
