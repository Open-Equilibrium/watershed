use meta_harness_core::{
    AgentEvent, ApprovalOption, Attached, Attachment, AttachmentKind, BranchChanges,
    BranchPullRequest, ChangedFile, ChatEvent, ChatEventKind, CompactFirst, Context, FileAsset,
    FileOperation, GitStatus, GuideAttention, GuideExcerpt, GuideFile, GuideNote, GuideRun,
    GuideStop, HandoffRequest, HtmlRender, ItemDetail, ItemId, ItemKind, ItemStatus, LineCount,
    McpSignIn, ModelChoice, ModelUsage, OptionValue, PendingRequest, PromptSuggestion,
    PullRequestArtifact, PullRequestCheck, PullRequestDetail, PullRequestFile, PullRequestLabel,
    PullRequestSummary, Question, Reaction, RepositoryDiff, Request, RequestId, ReviewGuide,
    ReviewGuideState, ReviewPosition, ReviewThread, SecretField, SecretRequest, SetupPhase,
    SetupScript, SetupStage, SetupStageKind, SetupStatus, Statistics, StepStatus, TaskStep,
    ThreadActivity, ThreadComment, ThreadEvent, ThreadFailure, TimelineEvent, ToolAction,
    ToolCalls, ToolUse, TurnDiff, TurnId, TurnStatistics, Usage, WorktreeSetup,
};

use crate::api::events::{
    BridgeChangeStatus, BridgeEvent, BridgeEventKind, BridgeFileChange, BridgeHtmlRender,
    BridgeItemKind, BridgeRenderHeight, BridgeSecretField, BridgeSecretRequest, BridgeStepStatus,
    BridgeTaskStep, BridgeUsage,
};
use crate::api::files::BridgeFileAsset;
use crate::api::git::{
    BridgeBranchPullRequest, BridgeGitStatus, BridgeGuideExcerpt, BridgeGuideRun, BridgeLineCount,
    BridgeLineSide, BridgePullRequestArtifact, BridgePullRequestCheck, BridgePullRequestFile,
    BridgePullRequestSummary, BridgeReaction, BridgeReviewPosition, BridgeTimelineEvent,
};
use crate::api::session::BridgeSecretValue;
use crate::api::thread::{BridgeContext, BridgeModelUsage, BridgeToolCalls, BridgeTurnStatistics};
use crate::api::timeline::{BridgeChatEventKind, BridgeFileOperation, BridgeToolAction};
use crate::convert;
use crate::mirror::Mirror;

fn sequenced(sequence: u64, event: AgentEvent) -> BridgeEvent {
    BridgeEvent::from(ThreadEvent { sequence, event })
}

fn listed(diff: &str) -> Vec<(String, BridgeChangeStatus, i64, i64)> {
    convert::diff_files(diff)
        .iter()
        .map(|(file, _)| (file.path.clone(), file.status, file.added, file.removed))
        .collect()
}

#[test]
fn a_diff_lists_each_file_with_its_status_and_line_counts() {
    let diff = "\
diff --git a/added.txt b/added.txt
new file mode 100644
--- /dev/null
+++ b/added.txt
@@ -0,0 +1,2 @@
+one
+two
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/old.txt b/new.txt
similarity index 80%
rename from old.txt
rename to new.txt
--- a/old.txt
+++ b/new.txt
@@ -1,2 +1,2 @@
 keep
-was
+is
diff --git a/lib.rs b/lib.rs
--- a/lib.rs
+++ b/lib.rs
@@ -1 +1 @@
--- a
+++ b
diff --git a/fix.patch b/fix.patch
new file mode 100644
--- /dev/null
+++ b/fix.patch
@@ -0,0 +1 @@
+diff --git a/src/x.rs b/src/x.rs
";
    assert_eq!(
        listed(diff),
        [
            ("added.txt".to_owned(), BridgeChangeStatus::Added, 2, 0),
            ("gone.txt".to_owned(), BridgeChangeStatus::Deleted, 0, 1),
            ("new.txt".to_owned(), BridgeChangeStatus::Renamed, 1, 1),
            ("lib.rs".to_owned(), BridgeChangeStatus::Modified, 1, 1),
            ("fix.patch".to_owned(), BridgeChangeStatus::Added, 1, 0),
        ]
    );
    let files = convert::diff_files(diff);
    assert!(files[2].1.starts_with("diff --git a/old.txt b/new.txt\n"));
    assert!(files[2].1.ends_with("+is\n"));
}

#[test]
fn a_task_list_crosses_with_its_steps_and_each_change_of_them() {
    let tasks = |statuses: [StepStatus; 2]| ItemDetail::Tasks {
        steps: ["Explore", "Explore › scraper-1"]
            .into_iter()
            .zip(statuses)
            .map(|(text, status)| TaskStep {
                text: text.to_owned(),
                status,
            })
            .collect(),
    };
    let shown = |statuses: [BridgeStepStatus; 2]| -> Vec<BridgeTaskStep> {
        ["Explore", "Explore › scraper-1"]
            .into_iter()
            .zip(statuses)
            .map(|(text, status)| BridgeTaskStep {
                text: text.to_owned(),
                status,
            })
            .collect()
    };

    let started = sequenced(
        1,
        AgentEvent::ItemStarted {
            turn: TurnId(1),
            item: ItemId(4),
            kind: ItemKind::TaskList,
            detail: tasks([StepStatus::Running, StepStatus::Pending]),
            at_ms: None,
            attached: Default::default(),
        },
    );
    let updated = sequenced(
        2,
        AgentEvent::ItemUpdated {
            item: ItemId(4),
            detail: tasks([StepStatus::Completed, StepStatus::Running]),
            attached: Default::default(),
        },
    );

    let started = started.item.expect("the task list item");
    assert_eq!(started.kind, BridgeItemKind::TaskList);
    assert_eq!(
        started.steps,
        shown([BridgeStepStatus::Running, BridgeStepStatus::Pending])
    );
    assert_eq!(updated.kind, BridgeEventKind::ItemUpdated);
    let updated = updated.item.expect("the updated item");
    assert_eq!((updated.id, updated.kind), (4, BridgeItemKind::TaskList));
    assert_eq!(
        updated.steps,
        shown([BridgeStepStatus::Completed, BridgeStepStatus::Running])
    );
}

#[test]
fn approvals_and_questions_write_out_the_hidden_characters_the_chat_shows() {
    let request = convert::request(PendingRequest {
        id: RequestId("r1".to_owned()),
        turn: TurnId(2),
        request: Request::Approval {
            kind: "command".to_owned(),
            prompt: "rm\u{202E}x\nls".to_owned(),
            reason: Some("why\u{2066}".to_owned()),
            options: vec![
                ApprovalOption {
                    decision: "accept".to_owned(),
                    label: "Allow\u{200B}".to_owned(),
                    warning: Some("careful\u{202E}\nnow".to_owned()),
                    scope: Some("project".to_owned()),
                },
                ApprovalOption {
                    decision: "acceptForSession".to_owned(),
                    label: "Always allow".to_owned(),
                    warning: None,
                    scope: None,
                },
            ],
        },
    });
    let approval = request.approval.expect("the approval");
    assert_eq!(
        approval.prompt, "rm<U+202E>x\nls",
        "a prompt keeps its line breaks"
    );
    assert_eq!(approval.reason.as_deref(), Some("why<U+2066>"));
    assert!(approval.options[0].for_project);
    assert!(!approval.options[1].for_project);
    assert_eq!(approval.options[0].label, "Allow<U+200B>");
    assert_eq!(
        approval.options[0].warning.as_deref(),
        Some("careful<U+202E>\nnow")
    );

    let request = convert::request(PendingRequest {
        id: RequestId("q1".to_owned()),
        turn: TurnId(2),
        request: Request::Questions(vec![Question {
            id: "which".to_owned(),
            header: "Pick\u{200B}\nnow".to_owned(),
            question: "Which?\u{202E}".to_owned(),
            options: vec![("a".to_owned(), "The\u{202E} first".to_owned())],
            multi_select: false,
            custom: true,
        }]),
    });
    let question = &request.questions[0];
    assert_eq!(
        question.header, "Pick<U+200B><U+000A>now",
        "a header stays on one line"
    );
    assert_eq!(question.question, "Which?<U+202E>");
    assert_eq!(question.descriptions, ["The<U+202E> first"]);

    let questions = vec![Question {
        id: "pick".to_owned(),
        header: "Pick".to_owned(),
        question: "Which?".to_owned(),
        options: vec![
            ("keep\u{202e}".to_owned(), String::new()),
            ("drop".to_owned(), String::new()),
        ],
        multi_select: true,
        custom: true,
    }];
    let shown = convert::request(PendingRequest {
        id: RequestId("r".to_owned()),
        turn: TurnId(1),
        request: Request::Questions(questions.clone()),
    });
    assert_eq!(shown.questions[0].options, ["keep<U+202E>", "drop"]);
    assert_eq!(
        convert::answer_values(
            &questions,
            "pick",
            vec!["keep<U+202E>".to_owned(), "drop".to_owned()],
            false
        ),
        ["keep\u{202e}", "drop"]
    );
    assert_eq!(
        convert::answer_values(&questions, "pick", vec!["keep<U+202E>".to_owned()], true),
        ["keep<U+202E>"]
    );
}

#[test]
fn a_secret_request_crosses_with_its_fields_and_hidden_characters_written_out() {
    let request = convert::request(PendingRequest {
        id: RequestId("s1".to_owned()),
        turn: TurnId(3),
        request: Request::Secret(SecretRequest {
            label: "Token\u{202E}".to_owned(),
            reason: "To call\u{200B}\nthe API".to_owned(),
            url: Some("https://example.com/tokens".to_owned()),
            file: true,
            fields: vec![SecretField {
                name: "token".to_owned(),
                label: "API\u{202E}\ntoken".to_owned(),
                placeholder: Some("tok_\u{2066}".to_owned()),
                secret: false,
                optional: true,
            }],
        }),
    });
    assert_eq!((request.id.as_str(), request.turn), ("s1", 3));
    assert!(request.approval.is_none() && request.questions.is_empty());
    assert_eq!(
        request.secret,
        Some(BridgeSecretRequest {
            label: "Token<U+202E>".to_owned(),
            reason: "To call<U+200B>\nthe API".to_owned(),
            url: Some("https://example.com/tokens".to_owned()),
            file: true,
            fields: vec![BridgeSecretField {
                name: "token".to_owned(),
                label: "API<U+202E><U+000A>token".to_owned(),
                placeholder: Some("tok_<U+2066>".to_owned()),
                secret: false,
                optional: true,
            }],
        })
    );
    let value = BridgeSecretValue {
        field: "token".to_owned(),
        value: "fake-secret-value".to_owned(),
    };
    assert!(!format!("{value:?}").contains("fake-secret-value"));
}

#[test]
fn statistics_and_the_context_window_cross_with_each_model_tool_and_turn() {
    let usage = Usage {
        input: 5,
        output: 6,
        cache_read: 7,
        cache_write: 8,
        reasoning: 9,
    };
    let statistics = convert::statistics(Statistics {
        models: vec![ModelUsage {
            model: "gpt\u{200b}".to_owned(),
            usage,
            responses: 2,
        }],
        tools: vec![ToolCalls {
            name: "Bash".to_owned(),
            succeeded: 3,
            failed: 1,
            cancelled: 0,
            open: 1,
            duration_ms: Some(40),
        }],
        turns: vec![TurnStatistics {
            entry: "4".to_owned(),
            prompt: "First line".to_owned(),
            started_ms: Some(100),
            ended_ms: Some(200),
            models: vec![ModelUsage {
                model: "m".to_owned(),
                usage,
                responses: 1,
            }],
            tool_ms: Some(30),
            failed: 1,
        }],
        started_ms: Some(100),
        ended_ms: Some(200),
    });
    assert_eq!(statistics.models[0].model, "gpt<U+200B>");
    assert_eq!(statistics.models[0].responses, 2);
    assert_eq!(statistics.models[0].usage.reasoning, 9);
    assert_eq!(
        statistics.tools,
        [BridgeToolCalls {
            name: "Bash".to_owned(),
            succeeded: 3,
            failed: 1,
            cancelled: 0,
            open: 1,
            duration_ms: Some(40),
        }]
    );
    assert_eq!(
        statistics.turns,
        [BridgeTurnStatistics {
            number: 4,
            prompt: "First line".to_owned(),
            started_ms: Some(100),
            ended_ms: Some(200),
            models: vec![BridgeModelUsage {
                model: "m".to_owned(),
                usage: BridgeUsage {
                    input: 5,
                    output: 6,
                    cache_read: 7,
                    cache_write: 8,
                    reasoning: 9,
                },
                responses: 1,
            }],
            tool_ms: Some(30),
            failed: 1,
        }]
    );
    assert_eq!(
        (statistics.started_ms, statistics.ended_ms),
        (Some(100), Some(200))
    );

    assert_eq!(
        convert::context(Context {
            tokens: Some(10),
            window: 100,
            compacts_at: Some(80),
        }),
        BridgeContext {
            tokens: Some(10),
            window: 100,
            compacts_at: Some(80),
        }
    );
}

#[test]
fn a_git_status_crosses_with_its_changes_counts_and_pull_request() {
    let status = convert::git_status(GitStatus {
        repository: true,
        branch: Some("feat".to_owned()),
        remote: true,
        provider: Some("GitHub".to_owned()),
        changes: vec![ChangedFile {
            path: "a\u{200b}.txt".to_owned(),
            added: 2,
            removed: 1,
        }],
        upstream: true,
        ahead: 1,
        ahead_of_default: Some(3),
        working_tree_lines: LineCount {
            added: 5,
            removed: 3,
        },
        branch_changes: Some(BranchChanges {
            base: Some("origin/main\u{202e}".to_owned()),
            lines: LineCount {
                added: 9,
                removed: 4,
            },
        }),
        pull_request: Some(BranchPullRequest {
            number: 42,
            title: "Add it".to_owned(),
            url: "https://example.invalid/42".to_owned(),
            state: "open".to_owned(),
            draft: true,
            base: "main".to_owned(),
        }),
        ..GitStatus::default()
    });
    assert_eq!(
        status,
        BridgeGitStatus {
            repository: true,
            branch: Some("feat".to_owned()),
            default_branch: false,
            remote: true,
            provider: Some("GitHub".to_owned()),
            changes: vec![BridgeFileChange {
                path: "a\u{200b}.txt".to_owned(),
                shown: "a<U+200B>.txt".to_owned(),
                status: BridgeChangeStatus::Modified,
                added: 2,
                removed: 1,
            }],
            working_added: 5,
            working_removed: 3,
            branch_base: Some("origin/main<U+202E>".to_owned()),
            branch_added: 9,
            branch_removed: 4,
            upstream: true,
            ahead: 1,
            behind: 0,
            ahead_of_default: Some(3),
            pull_request: Some(BridgeBranchPullRequest {
                number: 42,
                title: "Add it".to_owned(),
                url: "https://example.invalid/42".to_owned(),
                state: "open".to_owned(),
                draft: true,
                base: "main".to_owned(),
            }),
        }
    );
}

#[test]
fn a_file_asset_crosses_with_its_type_and_its_bytes_unchanged() {
    let asset = convert::file_asset(FileAsset {
        mime_type: "image/png".to_owned(),
        bytes: vec![137, 80, 78, 71],
    });
    assert_eq!(
        asset,
        BridgeFileAsset {
            mime_type: "image/png".to_owned(),
            bytes: vec![137, 80, 78, 71],
        }
    );
}

#[test]
fn a_pull_request_file_and_timeline_event_cross_with_hidden_characters_written_out() {
    let file = convert::pull_request_file(PullRequestFile {
        path: "src/\u{202e}a.rs".to_owned(),
        added: 2,
        removed: 1,
        patch: "+new\u{202e}\n".to_owned(),
    });
    assert_eq!(
        file,
        BridgePullRequestFile {
            key: "src/\u{202e}a.rs".to_owned(),
            path: "src/<U+202E>a.rs".to_owned(),
            added: 2,
            removed: 1,
            patch: "+new<U+202E>\n".to_owned(),
        }
    );
    let event = convert::timeline_event(TimelineEvent {
        oid: None,
        at: "2026-12-01T10:00:00.000Z".to_owned(),
        kind: "review".to_owned(),
        author: Some("octo\u{200b}".to_owned()),
        text: "Looks\u{202e} good".to_owned(),
        state: Some("APPROVED".to_owned()),
        id: Some("r1".to_owned()),
        reactions: vec![Reaction {
            content: "heart".to_owned(),
            count: 1,
            actors: vec!["an\u{200b}n".to_owned()],
            mine: false,
        }],
    });
    assert_eq!(
        event,
        BridgeTimelineEvent {
            oid: None,
            at: "2026-12-01T10:00:00.000Z".to_owned(),
            kind: "review".to_owned(),
            author: Some("octo<U+200B>".to_owned()),
            text: "Looks<U+202E> good".to_owned(),
            state: Some("APPROVED".to_owned()),
            id: Some("r1".to_owned()),
            reactions: Some(vec![BridgeReaction {
                content: "heart".to_owned(),
                count: 1,
                actors: vec!["an<U+200B>n".to_owned()],
                mine: false,
            }]),
        }
    );
}

#[test]
fn a_pull_request_list_entry_crosses_with_its_author_and_branches_with_hidden_characters_written_out()
 {
    let summary = convert::pull_request_summary(PullRequestSummary {
        number: 42,
        title: "Add\u{200b}it".to_owned(),
        url: "https://example.invalid/42".to_owned(),
        state: "open".to_owned(),
        draft: true,
        base: "main".to_owned(),
        head: "feature\u{202e}".to_owned(),
        author: Some("octo\u{200b}".to_owned()),
        updated: "2026-11-16T10:00:00.000Z".to_owned(),
        checks_state: Some("failing".to_owned()),
        review_decision: None,
        project: Some("/work/acme".to_owned()),
        repository: "owner/re\u{200b}po".to_owned(),
        created: "2026-11-15T10:00:00.000Z".to_owned(),
        labels: vec!["bug\u{202e}".to_owned()],
        review_requested: true,
        conflicting: true,
        authored: false,
        lines: Some(LineCount {
            added: 3,
            removed: 1,
        }),
    });
    assert_eq!(
        summary,
        BridgePullRequestSummary {
            number: 42,
            title: "Add<U+200B>it".to_owned(),
            url: "https://example.invalid/42".to_owned(),
            state: "open".to_owned(),
            draft: true,
            base: "main".to_owned(),
            head: "feature<U+202E>".to_owned(),
            author: Some("octo<U+200B>".to_owned()),
            updated: "2026-11-16T10:00:00.000Z".to_owned(),
            checks_state: Some("failing".to_owned()),
            review_decision: None,
            project: Some("/work/acme".to_owned()),
            repository: Some("owner/re<U+200B>po".to_owned()),
            created: Some("2026-11-15T10:00:00.000Z".to_owned()),
            labels: Some(vec!["bug<U+202E>".to_owned()]),
            review_requested: Some(true),
            conflicting: Some(true),
            authored: Some(false),
            lines: Some(BridgeLineCount {
                added: 3,
                removed: 1,
            }),
        }
    );
}

#[test]
fn a_pull_request_crosses_with_its_checks_action_and_prompts_with_hidden_characters_written_out() {
    let detail = convert::pull_request_detail(PullRequestDetail {
        number: 42,
        title: "Add\u{200b}it".to_owned(),
        body: "Adds\u{202e}it.\n".to_owned(),
        url: "https://example.invalid/42".to_owned(),
        state: "open".to_owned(),
        draft: false,
        base: "main".to_owned(),
        head: "feature".to_owned(),
        conflicting: false,
        files: 3,
        lines: LineCount {
            added: 12,
            removed: 4,
        },
        checks: vec![PullRequestCheck {
            name: "build\u{202e}".to_owned(),
            status: "failure".to_owned(),
            description: Some("exit\u{200b}1".to_owned()),
            url: None,
        }],
        checks_state: "failing".to_owned(),
        checks_summary: "1 of 1 failing".to_owned(),
        action: Some("fix".to_owned()),
        merge_method: "merge".to_owned(),
        merge_methods: vec!["merge".to_owned(), "squash".to_owned()],
        default_merge_method: Some("squash".to_owned()),
        auto_merge: Some(false),
        auto_merge_method: None,
        head_sha: Some("abc1234".to_owned()),
        abilities: meta_harness_core::PullRequestAbilities {
            edit_comment: true,
            edit: false,
            label: Some(false),
            verdicts: vec!["approve".to_owned()],
            workflow_approvals: 2,
            ..Default::default()
        },
        author: Some("octo\u{200b}".to_owned()),
        viewer: Some("ann".to_owned()),
        reviewers: vec!["b\u{202e}o".to_owned()],
        labels: vec![PullRequestLabel {
            name: "bug\u{200b}".to_owned(),
            color: Some("d73a4a".to_owned()),
        }],
        review_decision: Some("approved".to_owned()),
    });
    let can = detail.can.expect("the abilities cross");
    assert_eq!(
        (
            can.edit,
            can.label,
            can.request_reviewers,
            can.workflow_approvals
        ),
        (false, Some(false), None, 2)
    );
    assert_eq!(can.verdicts, ["approve"]);
    assert_eq!(detail.raw_title.as_deref(), Some("Add\u{200b}it"));
    assert_eq!(detail.raw_body.as_deref(), Some("Adds\u{202e}it.\n"));
    assert_eq!(detail.author.as_deref(), Some("octo<U+200B>"));
    assert_eq!(detail.viewer.as_deref(), Some("ann"));
    assert_eq!(detail.reviewers.unwrap(), ["b<U+202E>o"]);
    assert_eq!(detail.labels.unwrap()[0].name, "bug<U+200B>");
    assert_eq!(detail.review_decision.as_deref(), Some("approved"));
    assert_eq!(detail.merge_methods, ["merge", "squash"]);
    assert_eq!(detail.default_merge_method.as_deref(), Some("squash"));
    assert_eq!(
        (
            detail.auto_merge,
            detail.head_sha.as_deref(),
            detail.edit_comment
        ),
        (Some(false), Some("abc1234"), true)
    );
    assert_eq!(
        (detail.number, detail.files, detail.added, detail.removed),
        (42, 3, 12, 4)
    );
    assert_eq!(detail.title, "Add<U+200B>it");
    assert_eq!(detail.body, "Adds<U+202E>it.\n");
    assert_eq!(
        detail.checks,
        [BridgePullRequestCheck {
            name: "build<U+202E>".to_owned(),
            status: "failure".to_owned(),
            description: Some("exit<U+200B>1".to_owned()),
            url: None,
        }]
    );
    assert_eq!(detail.action.as_deref(), Some("fix"));
    assert!(detail.fix_prompt.contains("titled `Add<U+200B>it`"));
    assert!(
        detail
            .fix_prompt
            .ends_with("\nFailing checks:\n> build<U+202E>: exit<U+200B>1")
    );
    assert!(detail.resolve_prompt.starts_with(
        "PR #42 (https://example.invalid/42) conflicts with its base branch `main`. Its branch `feature` is"
    ));
}

#[test]
fn a_review_thread_crosses_with_hidden_characters_written_out_and_keeps_its_host_path() {
    let thread = convert::review_thread(ReviewThread {
        id: "t1".to_owned(),
        path: "src/\u{202e}a.rs".to_owned(),
        line: Some(7),
        side: "right".to_owned(),
        resolved: false,
        outdated: false,
        comments: vec![ThreadComment {
            id: "c1".to_owned(),
            author: Some("octo\u{200b}".to_owned()),
            body: "Fix\u{202e} this".to_owned(),
            at: "2026-12-01T10:00:00.000Z".to_owned(),
            can_edit: true,
            reactions: Vec::new(),
        }],
        comment_count: 1,
        more: None,
        can_resolve: true,
    });
    assert_eq!(thread.key, "src/\u{202e}a.rs");
    assert_eq!(thread.path, "src/<U+202E>a.rs");
    assert_eq!(thread.comments[0].author.as_deref(), Some("octo<U+200B>"));
    assert_eq!(thread.comments[0].body, "Fix<U+202E> this");
    assert!(thread.comments[0].can_edit);
}

#[test]
fn a_review_guide_crosses_with_hidden_characters_written_out_and_keeps_its_host_paths() {
    let guide = convert::review_guide(ReviewGuideState {
        guide: Some(ReviewGuide {
            head_sha: "old".to_owned(),
            generated_at: "2026-12-01T10:00:00.000Z".to_owned(),
            stops: vec![GuideStop {
                title: "The\u{202e} parser".to_owned(),
                summary: "Reads\u{200b} it.".to_owned(),
                attention: Some(GuideAttention {
                    kind: "risk".to_owned(),
                    note: "Unbounded\u{202e}.".to_owned(),
                }),
                excerpts: vec![GuideExcerpt {
                    path: "src/\u{202e}a.rs".to_owned(),
                    side: "new".to_owned(),
                    start: 3,
                    end: 9,
                    caption: "The loop".to_owned(),
                }],
                files: vec![GuideFile {
                    path: "src/b.rs".to_owned(),
                    note: Some("Moved\u{200b}".to_owned()),
                }],
                notes: vec![GuideNote {
                    path: "src/a.rs".to_owned(),
                    line: 4,
                    title: "Name".to_owned(),
                    body: "Rename\u{202e}.".to_owned(),
                }],
                questions: vec!["Bounded\u{200b}?".to_owned()],
            }],
        }),
        run: Some(GuideRun::Failed {
            head_sha: "abc1234".to_owned(),
            failed_at: "2026-12-02T10:00:00.000Z".to_owned(),
            detail: Some("No\u{202e} model".to_owned()),
        }),
        current_head_sha: Some("abc1234".to_owned()),
    });
    let shown = guide.guide.as_ref().unwrap();
    let stop = &shown.stops[0];
    assert_eq!(shown.head_sha, "old");
    assert_eq!(stop.title, "The<U+202E> parser");
    assert_eq!(stop.summary, "Reads<U+200B> it.");
    assert_eq!(
        (
            stop.attention_kind.as_deref(),
            stop.attention_note.as_deref()
        ),
        (Some("risk"), Some("Unbounded<U+202E>."))
    );
    assert_eq!(
        stop.excerpts,
        [BridgeGuideExcerpt {
            key: "src/\u{202e}a.rs".to_owned(),
            path: "src/<U+202E>a.rs".to_owned(),
            side: "new".to_owned(),
            start: 3,
            end: 9,
            caption: "The loop".to_owned(),
        }]
    );
    assert_eq!(stop.files[0].note.as_deref(), Some("Moved<U+200B>"));
    assert_eq!(stop.notes[0].body, "Rename<U+202E>.");
    assert_eq!(stop.questions, ["Bounded<U+200B>?"]);
    assert_eq!(
        guide.run,
        Some(BridgeGuideRun {
            failed: true,
            head_sha: "abc1234".to_owned(),
            at: "2026-12-02T10:00:00.000Z".to_owned(),
            detail: Some("No<U+202E> model".to_owned()),
        })
    );
    assert_eq!(guide.current_head_sha.as_deref(), Some("abc1234"));
}

#[test]
fn a_line_comment_needs_the_line_numbers_its_side_has() {
    let at = |side, old_line, new_line| BridgeReviewPosition {
        side,
        old_line,
        new_line,
    };
    assert_eq!(
        at(BridgeLineSide::Added, None, Some(4)).to_core(),
        Ok(ReviewPosition::Added { new_line: 4 })
    );
    assert_eq!(
        at(BridgeLineSide::Context, Some(3), Some(4)).to_core(),
        Ok(ReviewPosition::Context {
            old_line: 3,
            new_line: 4,
            side: "right".to_owned()
        })
    );
    for refused in [
        at(BridgeLineSide::Added, Some(4), None),
        at(BridgeLineSide::Deleted, Some(0), None),
        at(BridgeLineSide::Context, None, Some(4)),
    ] {
        assert!(refused.to_core().is_err());
    }
}

#[test]
fn a_finished_html_render_crosses_as_an_update_with_its_page_reference() {
    let updated = sequenced(
        3,
        AgentEvent::ItemUpdated {
            item: ItemId(7),
            detail: ItemDetail::HtmlRender(HtmlRender {
                attachment_id: "thread-1-abc\u{200b}-html".to_owned(),
                title: "Sales\u{200b}".to_owned(),
                height: 420,
                heights: vec![(728, 400)],
            }),
            attached: Default::default(),
        },
    );
    assert_eq!(updated.kind, BridgeEventKind::ItemUpdated);
    assert_eq!(
        updated.item.expect("the render item").render,
        Some(BridgeHtmlRender {
            attachment_id: "thread-1-abc\u{200b}-html".to_owned(),
            title: "Sales<U+200B>".to_owned(),
            height: 420,
            heights: vec![BridgeRenderHeight {
                width: 728,
                height: 400
            }],
        })
    );
}

#[test]
fn a_send_to_user_message_crosses_as_an_update_with_its_text() {
    let updated = sequenced(
        4,
        AgentEvent::ItemUpdated {
            item: ItemId(8),
            detail: ItemDetail::Sent {
                text: "## Draft".to_owned(),
            },
            attached: Default::default(),
        },
    );
    assert_eq!(
        updated.item.expect("the sent item").sent.as_deref(),
        Some("## Draft")
    );
}

#[test]
fn a_stopped_item_crosses_as_ended_and_stopped_but_not_failed() {
    let stopped = sequenced(
        5,
        AgentEvent::ItemCompleted {
            turn: TurnId(1),
            item: ItemId(9),
            kind: ItemKind::CommandExecution,
            text: String::new(),
            status: ItemStatus::Stopped,
            duration_ms: Some(40),
            at_ms: None,
            attached: Default::default(),
        },
    );
    let item = stopped.item.expect("the stopped item");
    assert!(item.ended && item.stopped && !item.failed);
}

#[test]
fn a_step_an_event_and_a_declined_end_cross_with_what_they_did() {
    let started = |kind, detail| {
        sequenced(
            1,
            AgentEvent::ItemStarted {
                turn: TurnId(1),
                item: ItemId(1),
                kind,
                detail,
                at_ms: Some(7),
                attached: Default::default(),
            },
        )
        .item
        .expect("the started item")
    };
    let edit = started(
        ItemKind::FileChange,
        ItemDetail::Tool {
            name: "edit".to_owned(),
            target: "a.rs".to_owned(),
            used: Some(Box::new(ToolUse {
                action: ToolAction::Edit,
                files: vec!["a\u{202E}.rs".to_owned()],
                operation: Some(FileOperation::Create),
                program: Some("cargo\u{200B}".to_owned()),
                tool: Some("open\u{2066}".to_owned()),
                act: Some("click\u{202E}".to_owned()),
                ..ToolUse::default()
            })),
        },
    );
    let used = edit.used.expect("what the step did");
    assert_eq!(edit.at_ms, Some(7));
    assert_eq!(used.action, BridgeToolAction::Edit);
    assert_eq!(used.operation, Some(BridgeFileOperation::Create));
    assert_eq!(used.files, ["a<U+202E>.rs"]);
    assert_eq!(used.program.as_deref(), Some("cargo<U+200B>"));
    assert_eq!(used.tool.as_deref(), Some("open<U+2066>"));
    assert_eq!(used.act.as_deref(), Some("click<U+202E>"));
    let compacted = started(
        ItemKind::Event,
        ItemDetail::Event(Box::new(ChatEvent {
            kind: ChatEventKind::Compaction,
            tokens: Some((900, 90)),
            from: vec!["Codex\u{202E}".to_owned()],
            to: Some("Claude\u{200B}".to_owned()),
            note: Some("Then\u{202E} push".to_owned()),
            request: Some(HandoffRequest {
                id: "ask".to_owned(),
                environment: Some("b".to_owned()),
                project: None,
            }),
            link: Some("link".to_owned()),
            ..ChatEvent::default()
        })),
    )
    .event
    .expect("what happened");
    assert_eq!(compacted.kind, BridgeChatEventKind::Compaction);
    assert_eq!(
        (compacted.tokens_before, compacted.tokens_after),
        (Some(900), Some(90))
    );
    assert_eq!(compacted.from, ["Codex<U+202E>"]);
    assert_eq!(compacted.to.as_deref(), Some("Claude<U+200B>"));
    assert_eq!(compacted.note.as_deref(), Some("Then<U+202E> push"));
    assert_eq!(compacted.request.expect("the request").id, "ask");
    assert_eq!(compacted.link.as_deref(), Some("link"));
    let declined = sequenced(
        2,
        AgentEvent::ItemCompleted {
            turn: TurnId(1),
            item: ItemId(1),
            kind: ItemKind::CommandExecution,
            text: String::new(),
            status: ItemStatus::Declined,
            duration_ms: None,
            at_ms: None,
            attached: Attached {
                files: vec![Attachment {
                    kind: AttachmentKind::File,
                    id: "f".to_owned(),
                    name: "a\u{202E}.txt".to_owned(),
                    mime_type: "text/plain".to_owned(),
                    size_bytes: 1,
                }],
                sizes: Vec::new(),
                fresh_session: true,
            },
        },
    )
    .item
    .expect("the declined item");
    assert!(declined.fresh_session);
    let file = declined.files[0].clone();
    assert_eq!(
        (&*file.name, &*file.shown),
        ("a\u{202E}.txt", "a<U+202E>.txt")
    );
    assert_eq!(Attachment::from(file).name, "a\u{202E}.txt");
    assert!(declined.stopped && declined.declined && !declined.failed);
}

#[test]
fn a_started_item_crosses_with_the_request_warning_or_message_id_it_names() {
    let started = |kind, detail| {
        sequenced(
            6,
            AgentEvent::ItemStarted {
                turn: TurnId(2),
                item: ItemId(4),
                kind,
                detail,
                at_ms: None,
                attached: Default::default(),
            },
        )
        .item
        .expect("the started item")
    };
    let approval = started(
        ItemKind::ApprovalRequest,
        ItemDetail::Request {
            request: RequestId("req-5".to_owned()),
        },
    );
    assert_eq!(approval.kind, BridgeItemKind::ApprovalRequest);
    assert_eq!(approval.request_id.as_deref(), Some("req-5"));
    let notice = started(
        ItemKind::SystemNotice,
        ItemDetail::Notice {
            warning: true,
            sign_in: Some(McpSignIn {
                server: "lin\u{202E}ear".to_owned(),
                requested: true,
                at_ms: Some(7),
            }),
        },
    );
    assert_eq!(notice.kind, BridgeItemKind::SystemNotice);
    assert!(notice.warning);
    let sign_in = notice.mcp_sign_in.expect("a sign-in");
    assert_eq!(sign_in.server, "lin<U+202E>ear");
    assert!(sign_in.requested);
    assert_eq!(sign_in.at_ms, Some(7));
    let message = started(
        ItemKind::AssistantMessage,
        ItemDetail::Message {
            message_id: "msg-42".to_owned(),
        },
    );
    assert_eq!(message.message_id.as_deref(), Some("msg-42"));
}

#[test]
fn a_thread_title_writes_out_its_hidden_characters_for_the_header_and_keeps_them_when_typed_back() {
    assert_eq!(
        convert::thread_title("Plan\u{202E}x".to_owned()),
        "Plan<U+202E>x"
    );
    assert_eq!(
        convert::thread_title_input("Plan<U+202E>x".to_owned()),
        "Plan\u{202E}x"
    );
}

#[test]
fn a_model_choice_keeps_which_options_are_switched_on_or_off() {
    let choice = ModelChoice {
        instance: "claudeAgent".to_owned(),
        model: "claude-opus-5-5".to_owned(),
        options: vec![
            ("mode".to_owned(), OptionValue::Text("true".to_owned())),
            ("fastMode".to_owned(), OptionValue::Toggle(false)),
        ],
    };
    let shown = convert::model_choice(&choice);
    assert_eq!(shown.values, ["true", "false"]);
    assert_eq!(convert::to_model_choice(shown).unwrap(), choice);
}

#[test]
fn an_artifact_shows_hidden_characters_and_keeps_the_page_as_sent() {
    let artifact = PullRequestArtifact {
        number: 3,
        name: "Re\u{202e}port".to_owned(),
        author: Some("an\u{200b}n".to_owned()),
        commit: Some("abc".to_owned()),
        markdown: Some("one\ntw\u{200b}o".to_owned()),
        html_updated: None,
    };
    let shown: BridgePullRequestArtifact = artifact.mirror();
    assert_eq!(shown.name, "Re<U+202E>port");
    assert_eq!(shown.author.as_deref(), Some("an<U+200B>n"));
    assert_eq!(shown.markdown.as_deref(), Some("one\ntw<U+200B>o"));
    let html = convert::artifact_html("<b>\u{202e}</b>".to_owned());
    assert_eq!(
        (html.source.as_str(), html.page.as_str()),
        ("<b><U+202E></b>", "<b>\u{202e}</b>")
    );
}

#[test]
fn what_a_thread_waits_on_or_failed_with_crosses_with_its_hidden_characters_shown() {
    let activity = ThreadActivity {
        suggestion: Some(PromptSuggestion {
            run: "r".to_owned(),
            text: "Run\nit\u{202E}".to_owned(),
        }),
        compact_first: Some(CompactFirst {
            tokens: 210_000,
            from_ms: 5,
        }),
        setup: Some(WorktreeSetup {
            phase: SetupPhase::Failed,
            started_ms: Some(1),
            ended_ms: Some(2),
            branch: Some("t3/a\u{200B}".to_owned()),
            base: Some("main".to_owned()),
            worktree: None,
            script: Some(SetupScript {
                name: "Install".to_owned(),
                command: "npm ci".to_owned(),
                terminal: "setup-1".to_owned(),
            }),
            stages: vec![SetupStage {
                kind: SetupStageKind::Script,
                status: SetupStatus::Failed,
                started_ms: Some(1),
                ended_ms: None,
                percent: Some(40),
                detail: None,
                tail: vec!["no\u{202E}".to_owned()],
            }],
            error: Some("Exit 1".to_owned()),
            handed_off: true,
        }),
        failure: Some(ThreadFailure {
            message: "No credit\u{202E}".to_owned(),
            detail: None,
            source: "e@1".to_owned(),
        }),
        revision: 3,
        ..ThreadActivity::default()
    };
    let shown = sequenced(
        1,
        AgentEvent::ActivityChanged {
            activity: Box::new(activity),
        },
    )
    .activity
    .expect("the activity");
    assert_eq!(shown.revision, 3);
    assert_eq!(shown.suggestion.unwrap().text, "Run\nit<U+202E>");
    assert_eq!(shown.compact_first.unwrap().from_ms, 5);
    assert_eq!(shown.failure.unwrap().message, "No credit<U+202E>");
    let setup = shown.setup.unwrap();
    assert_eq!(setup.branch.as_deref(), Some("t3/a<U+200B>"));
    assert_eq!(setup.script.unwrap().terminal, "setup-1");
    assert_eq!(setup.stages[0].tail, ["no<U+202E>"]);
    assert!(setup.handed_off);
}

#[test]
fn a_turn_diff_names_the_files_of_each_repository_from_the_threads_folder() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-one\n+two\n";
    let repository = |name: &str, folder: &str, diff: &str| RepositoryDiff {
        name: name.to_owned(),
        repository_path: format!("/p/{name}"),
        relative_path: folder.to_owned(),
        diff: diff.to_owned(),
    };
    let sections = convert::diff_sections(TurnDiff {
        diff: patch.to_owned(),
        repositories: vec![
            repository("api", "api", patch),
            repository("web", "../web", patch),
            repository("quiet", "quiet", ""),
        ],
    });
    let listed: Vec<_> = sections
        .iter()
        .map(|(section, patches)| {
            assert_eq!(patches.len(), 1);
            assert!(patches[0].contains("+two"));
            (
                section.repository_path.as_deref(),
                section.name.as_str(),
                section.folder.as_str(),
                section.files[0].path.as_str(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (None, "", "", "a.rs"),
            (Some("/p/api"), "api", "api", "api/a.rs"),
            (Some("/p/web"), "web", "../web", "../web/a.rs"),
        ]
    );
    let plain = convert::diff_sections(TurnDiff {
        diff: String::new(),
        repositories: Vec::new(),
    });
    assert!(plain.is_empty());
}

#[test]
fn a_linked_thread_crosses_with_its_names_and_failures_made_visible() {
    use crate::api::linked_thread::{BridgeLinkedThreadFrame, BridgeLinkedThreadProblem};
    use meta_harness_core::{LinkedThreadFailure, LinkedThreadFrame, LinkedThreadProblem};
    let crossed = crate::api::linked_thread::linked_frame;
    let title = crossed(LinkedThreadFrame::Title("Port\u{202e}o".to_owned()));
    assert!(!title.title.unwrap().contains('\u{202e}'));
    let failure = LinkedThreadFailure {
        problem: LinkedThreadProblem::Expired,
        label: Some("Office\u{202e} Mac".to_owned()),
        message: "Its pairing\u{202e} ended.".to_owned(),
    };
    let failed = crossed(LinkedThreadFrame::Failure(Some(failure)))
        .failure
        .unwrap();
    assert_eq!(failed.problem, BridgeLinkedThreadProblem::Expired);
    assert!(!format!("{}{}", failed.label.unwrap(), failed.message).contains('\u{202e}'));
    assert_eq!(
        crossed(LinkedThreadFrame::Failure(None)),
        BridgeLinkedThreadFrame::default()
    );
}
