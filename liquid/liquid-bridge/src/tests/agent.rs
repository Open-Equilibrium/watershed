use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use meta_harness_core::{GitAction, ProjectScriptConfig, ReviewVerdict, Service};

use super::t3::{Home, new_session, scripted, start, stop, until};
use crate::api::attachments::BridgeAttachmentKind;
use crate::api::details::BridgeLineageRelation;
use crate::api::events::{
    BridgeChangeStatus, BridgeDiffKind, BridgeDiffSource, BridgeEvent, BridgeEventKind,
    BridgeItemKind,
};
use crate::api::git::BridgeGitProgressKind;
use crate::api::host_settings::BridgeHostSettingsPatch;
use crate::api::project_settings::BridgeProjectSettingsPatch;
use crate::api::provider_setup::{
    BridgeNewProvider, BridgePastedBack, BridgeSignInCode, BridgeSignInPhase,
};
use crate::api::session::{
    AgentHost, AgentProject, AgentSession, BridgeModelFavorite, BridgeNewSession, BridgeOutgoing,
    BridgePermissions, BridgePreviewAnnotation, BridgeReviewComment, BridgeThreadChange,
    BridgeThreadReference, BridgeThreadSummary,
};
use crate::api::thread::{BridgeSnapshot, BridgeTurnStatus};
use crate::api::thread_tools::{BridgeSetChoice, BridgeToolChanges};
use crate::state::locked;

const STREAM_DEADLINE: Duration = Duration::from_secs(60);

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .is_ok_and(|status| status.success());
    assert!(ok, "git {args:?}");
}

struct Fixture(Home);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let home = Home::new(&NEXT.fetch_add(1, Ordering::Relaxed).to_string());
        let repo = home.0.join("repo");
        std::fs::create_dir_all(&repo).expect("folders");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.name", "Bridge"]);
        git(&repo, &["config", "user.email", "bridge@example.invalid"]);
        std::fs::write(repo.join("README.md"), "bridge\n").expect("readme");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "start"]);
        Self(home)
    }

    fn repo(&self) -> PathBuf {
        self.0.0.join("repo")
    }

    fn home(&self) -> PathBuf {
        self.0.0.join("meta-harness")
    }

    fn push_to_origin(&self) {
        git(
            &self.0.0,
            &["init", "-q", "--bare", "-b", "main", "remote.git"],
        );
        let remote = self.0.0.join("remote.git");
        git(
            &self.repo(),
            &["remote", "add", "origin", &remote.to_string_lossy()],
        );
        git(&self.repo(), &["push", "-q", "-u", "origin", "main"]);
    }
}

fn host(fixture: &Fixture) -> (Service, AgentHost) {
    start(&fixture.home())
}

fn fresh_thread() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("thread-{:024x}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn begin(project: &AgentProject, prompt: &str) -> AgentSession {
    project
        .start(BridgeNewSession {
            base: Some("main".to_owned()),
            ..new_session(fresh_thread(), prompt)
        })
        .expect("session starts")
}

fn send(session: &AgentSession, prompt: &str) {
    session
        .send(
            prompt.to_owned(),
            false,
            BridgeOutgoing::default(),
            false,
            false,
        )
        .expect("sent");
}

fn turn_ended(event: &BridgeEvent) -> bool {
    matches!(
        event.kind,
        BridgeEventKind::TurnCompleted | BridgeEventKind::TurnAborted
    )
}

fn follows(snapshot: &BridgeSnapshot, event: &BridgeEvent) -> bool {
    event.sequence > snapshot.sequence
}

fn follow_until(
    session: &AgentSession,
    done: impl Fn(&AgentSession, &BridgeSnapshot, &[BridgeEvent]) -> bool,
) -> (BridgeSnapshot, Vec<BridgeEvent>) {
    let (sender, receiver) = mpsc::channel();
    let snapshot = session
        .forward(move |event| sender.send(event).is_ok())
        .expect("the session follows");
    let deadline = Instant::now() + STREAM_DEADLINE;
    let mut events = Vec::new();
    while !done(session, &snapshot, &events) {
        let Some(event) = next_before(&receiver, deadline) else {
            let told: Vec<_> = events.iter().map(|e| (e.sequence, e.kind)).collect();
            let now = session.snapshot();
            panic!("the session goes on before its deadline: told {told:?}, now {now:#?}");
        };
        assert!(event.kind == BridgeEventKind::FellBehind || follows(&snapshot, &event));
        events.push(event);
        session.confirm_applied(i64::try_from(events.len()).expect("count"));
    }
    (snapshot, events)
}

fn next_before<T>(receiver: &mpsc::Receiver<T>, deadline: Instant) -> Option<T> {
    let left = deadline.checked_duration_since(Instant::now())?;
    receiver.recv_timeout(left).ok()
}

fn receive_until(
    receiver: &mpsc::Receiver<BridgeEvent>,
    done: impl Fn(&BridgeEvent) -> bool,
) -> Vec<BridgeEvent> {
    let deadline = Instant::now() + STREAM_DEADLINE;
    let mut events = Vec::new();
    loop {
        let event =
            next_before(receiver, deadline).expect("the session goes on before its deadline");
        let last = done(&event);
        events.push(event);
        if last {
            return events;
        }
    }
}

fn follow(session: &AgentSession, done: impl Fn(&AgentSession) -> bool) -> Vec<BridgeEvent> {
    follow_until(session, |session, _, _| done(session)).1
}

fn follow_turns(session: &AgentSession, turns: usize) -> (BridgeSnapshot, Vec<BridgeEvent>) {
    follow_until(session, |session, snapshot, events| {
        let running = snapshot.turns.iter().any(|t| {
            matches!(
                t.status,
                BridgeTurnStatus::Queued | BridgeTurnStatus::Running
            )
        });
        completed(turns)(session) && (!running || events.iter().any(turn_ended))
    })
}

fn answer_reached_liquid(snapshot: &BridgeSnapshot, events: &[BridgeEvent]) -> bool {
    events
        .iter()
        .any(|e| e.kind == BridgeEventKind::ItemCompleted && e.text.as_deref() == Some("Appended."))
        || snapshot
            .transcript
            .iter()
            .any(|item| item.text == "Appended.")
}

fn answered(event: &BridgeEvent, text: &str) -> bool {
    event.kind == BridgeEventKind::ItemCompleted && event.text.as_deref() == Some(text)
}

fn completed(n: usize) -> impl Fn(&AgentSession) -> bool {
    move |session| {
        session
            .turns()
            .expect("the turns")
            .iter()
            .filter(|t| t.status == BridgeTurnStatus::Completed && t.checkpoint)
            .count()
            >= n
    }
}

#[test]
fn a_session_starts_under_its_given_id_branch_and_title_and_only_a_built_in_one_is_liquid_ai() {
    let _listing = super::LISTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let built_in = |folder: &Path, thread: String| {
        project.start_built_in_in(
            folder,
            BridgeNewSession {
                title: Some("Own title".to_owned()),
                base: Some("main".to_owned()),
                branch: Some("8-own".to_owned()),
                ..new_session(thread, "built")
            },
        )
    };
    let blocked = fixture.0.0.join("blocked");
    std::fs::write(&blocked, "a file, not a folder").unwrap();
    assert!(built_in(&blocked, fresh_thread()).is_err());
    assert!(host.threads().unwrap().is_empty());
    let folder = fixture.0.0.join("threads");
    let refused = "thread-not-hex".to_owned();
    assert!(built_in(&folder, refused.clone()).is_err());
    assert!(crate::threads::profile_of(&folder, &refused).is_none());
    let built = built_in(&folder, fresh_thread()).expect("session starts");
    let given = "thread-0123456789abcdef01234567".to_owned();
    let ordinary = project
        .start(BridgeNewSession {
            title: Some("Given title".to_owned()),
            base: Some("main".to_owned()),
            branch: Some("7-given".to_owned()),
            ..new_session(given.clone(), "given")
        })
        .expect("session starts");
    assert_eq!(ordinary.id(), given);
    let named = |id: &str, title: &str, branch: &str| {
        let threads = host.threads().unwrap();
        let listed = threads.iter().find(|listed| listed.thread.id == id)?;
        let thread = &listed.thread;
        Some([thread.title == title, thread.branch.as_ref()? == branch])
    };
    until(|| named(&given, "Given title", "7-given") == Some([true, true]));
    until(|| named(&built.id(), "Own title", "8-own").is_some());
    assert_eq!(
        named(&built.id(), "Own title", "8-own"),
        Some([false, false])
    );
    assert!(built.built_in_in(&folder).unwrap());
    assert!(!ordinary.built_in_in(&folder).unwrap());
    stop(service);
}

#[test]
fn an_agent_whose_registry_write_fails_is_removed_and_a_retry_creates_one_named_as_typed_back() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let root = fixture.repo().to_string_lossy().into_owned();
    let blocked = fixture.0.0.join("blocked");
    std::fs::write(&blocked, "a file, not a folder").unwrap();
    let start = |folder: &Path| {
        host.agent_start_in(
            folder,
            root.clone(),
            scripted(),
            BridgePermissions::FullAccess,
            "hello".to_owned(),
            None,
            BridgeSetChoice::no_set(),
        )
    };
    assert!(start(&blocked).is_err());
    assert!(host.agents().unwrap().is_empty());
    let created = start(&fixture.0.0.join("threads")).unwrap();
    assert_eq!(host.agents().unwrap().len(), 1);
    let renamed = host
        .agent_update(
            created.name,
            Some("Plan<U+200B>x".to_owned()),
            None,
            None,
            None,
            None,
        )
        .unwrap();
    assert_eq!(renamed.title, "Plan<U+200B>x");
    stop(service);
}

#[test]
fn a_session_streams_diffs_reverts_and_exports_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let session = begin(&project, "append first");
    until(|| completed(1)(&session));
    let (snapshot, events) = follow_turns(&session, 1);
    assert!(
        answer_reached_liquid(&snapshot, &events),
        "the answer reaches Liquid"
    );
    send(&session, "append second");
    follow_turns(&session, 2);

    let sections = session.turn_diff(2, 2, false).expect("changes").sections;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].repository_path, None);
    let changes = &sections[0].files;
    assert_eq!(changes.len(), 1);
    assert_eq!(
        (changes[0].path.as_str(), changes[0].added),
        ("contract.txt", 1)
    );
    assert_eq!(changes[0].status, BridgeChangeStatus::Modified);
    let patch = session
        .turn_patch(1, 2, "contract.txt".to_owned(), false)
        .expect("patch")
        .lines;
    assert!(patch.text.ends_with("firstsecond") && patch.before.ends_with(&[0, 0]));
    let statistics = session.statistics().expect("statistics");
    assert_eq!(statistics.turns, 2);

    let downloads = fixture.0.0.join("Downloads");
    std::fs::create_dir_all(&downloads).expect("downloads");
    let folder = session
        .export_record_to(&downloads, "host", "2026-11-15")
        .expect("exported");
    assert!(folder.starts_with(&downloads), "{}", folder.display());
    let record: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("record.json")).expect("record"))
            .expect("json");
    assert_eq!(record["turns"].as_array().map(Vec::len), Some(2));
    assert_eq!(record["turns"][1]["changedFiles"], 1);
    assert_eq!(record["turns"][1]["files"][0]["path"], "contract.txt");
    assert!(folder.join("thread.json").is_file() && folder.join("README.txt").is_file());

    assert_eq!(session.revert(2, true).expect("reverted"), "append second");
    follow(&session, |s| s.turns().expect("the turns").len() == 1);
    let worktree = PathBuf::from(
        session
            .worktree()
            .expect("the worktree")
            .expect("own worktree"),
    );
    assert_eq!(
        std::fs::read_to_string(worktree.join("contract.txt")).expect("file"),
        "first\n"
    );
    let snapshot = session.snapshot().expect("the snapshot");
    assert!(
        snapshot
            .transcript
            .iter()
            .all(|item| item.text != "append second"),
        "the reverted prompt left the Chat"
    );
    assert!(
        snapshot.transcript.iter().any(
            |item| item.item.kind == BridgeItemKind::UserMessage && item.text == "append first"
        )
    );
    stop(service);
}

#[test]
fn follows_resume_after_meta_harness_restarts() {
    let fixture = Fixture::new();
    let (service, bridge) = host(&fixture);
    let project = project_at(&bridge, &fixture.repo());
    let session = begin(&project, "append first");
    let (sender, receiver) = mpsc::channel();
    let snapshot = session
        .forward(move |event| sender.send(event).is_ok())
        .expect("the session follows");
    if !snapshot
        .turns
        .iter()
        .any(|t| t.status == BridgeTurnStatus::Completed)
    {
        receive_until(&receiver, |e| e.kind == BridgeEventKind::TurnCompleted);
    }
    let (servers, servers_seen) = mpsc::channel();
    session.servers_subscribe().expect("the servers");
    session
        .servers_with(move |list| servers.send(list).is_ok())
        .expect("the servers follow");
    let (tasks, tasks_seen) = mpsc::channel();
    session.automations_with(1, move |list| tasks.send(list).is_ok());
    assert_eq!(tasks_seen.recv().expect("the scheduled tasks"), Ok(vec![]));
    let (lineage, lineage_seen) = mpsc::channel();
    session.lineage_subscribe().expect("the lineage");
    session
        .lineage_with(move |result| lineage.send(result).is_ok())
        .expect("the lineage follows");

    stop(service);
    std::thread::sleep(Duration::from_secs(1));
    while servers_seen.try_recv().is_ok() {}
    while tasks_seen.try_recv().is_ok() {}
    while lineage_seen.try_recv().is_ok() {}
    let (first, first_seen) = mpsc::channel();
    session.automations_with(2, move |list| first.send(list).is_ok());
    let lost = first_seen.recv_timeout(Duration::from_secs(10));
    assert!(lost.expect("the lost connection is told").is_err());
    let (service, _) = host(&fixture);
    receive_until(&receiver, |e| e.kind == BridgeEventKind::FellBehind);
    send(&session, "append second");
    let events = receive_until(&receiver, turn_ended);
    assert!(
        events.iter().any(|e| answered(e, "append second")),
        "the second turn reaches Liquid: {events:?}"
    );
    let wait = Duration::from_secs(60);
    servers_seen.recv_timeout(wait).expect("the servers resume");
    tasks_seen
        .recv_timeout(wait)
        .expect("the scheduled tasks resume")
        .expect("the scheduled tasks are read again");
    let deadline = Instant::now() + STREAM_DEADLINE;
    assert!(
        std::iter::from_fn(|| next_before(&lineage_seen, deadline)).any(|read| read.is_ok()),
        "the lineage resumes before its deadline"
    );
    stop(service);
}

#[test]
fn an_event_stream_takes_the_subscription_it_names() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let session = begin(&project_at(&host, &fixture.repo()), "append first");
    let first = session.subscribe().expect("the first subscription");
    send(&session, "append second");
    follow_turns(&session, 2);
    let second = session.subscribe().expect("the second subscription");
    assert_ne!(first.id, second.id);

    let (sender, received) = mpsc::channel();
    session
        .events_with(first.id, move |event| sender.send(event).is_ok())
        .expect("the first subscription streams");
    let event = received
        .recv_timeout(Duration::from_secs(60))
        .expect("the first subscription's events");
    assert!(
        follows(&first.snapshot, &event) && !follows(&second.snapshot, &event),
        "{event:?} is not between the snapshots"
    );
    assert!(
        session.events_with(first.id, |_| true).is_err(),
        "a subscription streams once"
    );
    assert!(
        session.events_with(first.id + 1000, |_| true).is_err(),
        "an unknown subscription is an error"
    );
    for _ in 0..4 {
        session.subscribe().expect("a newer subscription");
    }
    assert!(
        session.events_with(second.id, |_| true).is_err(),
        "an abandoned subscription ends"
    );
    stop(service);
}

#[test]
fn closing_liquid_leaves_the_service_running() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let home = fixture.home().to_string_lossy().into_owned();
    drop(host);
    let reconnected = AgentHost::connect(Some(home)).expect("the service still runs");
    assert!(
        reconnected
            .providers()
            .is_ok_and(|providers| !providers.is_empty())
    );
    stop(service);
    assert!(
        reconnected.providers().is_err(),
        "a stopped service answers no call"
    );
}

#[test]
fn a_project_starts_finds_opens_archives_and_deletes_its_sessions() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let first = begin(&project, "append first");
    follow_turns(&first, 1);
    let worktree = PathBuf::from(
        first
            .worktree()
            .expect("the worktree")
            .expect("its own worktree"),
    );
    let second = project
        .start(BridgeNewSession {
            worktree: Some(worktree.to_string_lossy().into_owned()),
            ..new_session(fresh_thread(), "append second")
        })
        .expect("session starts in the existing worktree");
    follow_turns(&second, 1);
    assert_eq!(
        second.worktree().expect("the worktree").map(PathBuf::from),
        Some(worktree.clone())
    );
    assert_eq!(listed_in(&host, &fixture.repo()).len(), 2);
    assert!(!project.only_session_in_worktree(first.id()).expect("query"));
    assert_eq!(project.open(second.id()).expect("opened").id(), second.id());

    project.archive(first.id(), true).expect("archived");
    project.archive(first.id(), false).expect("restored");
    project.delete(second.id(), false).expect("deleted");
    until(|| listed_in(&host, &fixture.repo()).len() == 1);
    assert!(project.only_session_in_worktree(first.id()).expect("query"));
    project
        .delete(first.id(), true)
        .expect("deleted with its worktree");
    until(|| listed_in(&host, &fixture.repo()).is_empty());
    until(|| !worktree.exists());

    let checkout = project
        .start(new_session(fresh_thread(), "Done."))
        .expect("session starts in the project folder");
    follow_turns(&checkout, 1);
    assert_eq!(checkout.worktree().expect("the worktree"), None);
    let forked = fresh_thread();
    checkout
        .fork(1, forked.clone())
        .expect("forked from the first turn");
    assert!(
        host.threads()
            .expect("the threads")
            .iter()
            .any(|listed| listed.thread.id == forked),
        "a fork is a session of its own under the id Liquid gave it"
    );
    stop(service);
}

#[test]
fn a_draft_start_carries_its_annotations_and_diff_comments_into_the_first_message() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let comment = BridgeReviewComment {
        section_id: "turn:1".to_owned(),
        section_title: "Turn 1".to_owned(),
        file_path: "contract.txt".to_owned(),
        start_index: 0,
        end_index: 1,
        range_label: "+1".to_owned(),
        text: "Rename this.".to_owned(),
        diff: "+first".to_owned(),
        fence_language: Some("diff".to_owned()),
    };
    let annotation = BridgePreviewAnnotation {
        page_url: "http://localhost:3000/".to_owned(),
        page_title: Some("Home".to_owned()),
        comment: "Make this larger.".to_owned(),
        elements: Vec::new(),
        region_count: 0,
        stroke_count: 0,
        screenshot: None,
        style_changes: Vec::new(),
    };
    let session = project
        .start(BridgeNewSession {
            base: Some("main".to_owned()),
            outgoing: BridgeOutgoing {
                review_comments: vec![comment],
                preview_annotations: vec![annotation],
                threads: vec![BridgeThreadReference {
                    environment: "env-1".to_owned(),
                    thread: "thread-2".to_owned(),
                    title: "Side chat".to_owned(),
                }],
                ..BridgeOutgoing::default()
            },
            ..new_session(fresh_thread(), "Please fix it")
        })
        .expect("session starts");
    follow_turns(&session, 1);

    let downloads = fixture.0.0.join("Downloads");
    std::fs::create_dir_all(&downloads).expect("downloads");
    let folder = session
        .export_record_to(&downloads, "host", "2026-11-15")
        .expect("exported");
    let thread: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("thread.json")).expect("thread"))
            .expect("json");
    let message = thread["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|m| {
            m["text"]
                .as_str()
                .is_some_and(|t| t.contains("Please fix it"))
        })
        .expect("T3 stores the first message");
    let records = message["context"]["records"].as_array().expect("records");
    let kinds: Vec<&str> = records.iter().filter_map(|r| r["kind"].as_str()).collect();
    assert_eq!(kinds, ["review-comment", "preview-annotation", "thread"]);
    assert_eq!(records[1]["comment"], "Make this larger.");
    stop(service);
}

#[test]
fn the_details_card_reads_and_acts_on_a_session_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    assert!(
        !host
            .environment_name()
            .expect("the host has a name")
            .is_empty()
    );
    let project = project_at(&host, &fixture.repo());
    let session = begin(&project, "append first");
    follow_turns(&session, 1);
    assert!(session.servers_subscribe().expect("servers").is_empty());
    let (tasks, listed) = mpsc::channel();
    session.automations_with(1, move |list| tasks.send(list).is_ok());
    assert_eq!(listed.recv().expect("the automations"), Ok(vec![]));
    session.usage_limits().expect("usage limits");
    let sources = session.source_limits().expect("no usage providers");
    assert!(sources.is_empty());

    let fork_id = fresh_thread();
    session.fork(1, fork_id.clone()).expect("forked");
    let fork = project.open(fork_id.clone()).expect("opened");
    fork.send(
        "append in fork".to_owned(),
        false,
        BridgeOutgoing::default(),
        false,
        false,
    )
    .expect("sent");
    until(|| {
        fork.turns().expect("the turns").iter().any(|t| {
            t.prompt == "append in fork" && t.status == BridgeTurnStatus::Completed && t.checkpoint
        })
    });
    let parent = session.lineage_subscribe().expect("lineage");
    assert!(
        parent
            .rows
            .iter()
            .any(|row| { row.thread_id == fork_id && row.relation == BridgeLineageRelation::Fork })
    );
    let lineage = fork.lineage_subscribe().expect("the fork's lineage");
    assert!(lineage.can_merge && lineage.rows.iter().any(|row| row.merge_target));
    fork.merge_back().expect("merged back");
    stop(service);
}

#[test]
fn a_side_chat_hangs_on_its_thread_and_goes_only_while_nothing_was_asked_in_it() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let session = begin(&project, "append first");
    follow_turns(&session, 1);
    let parent = session.id();
    let side_chat_of = |id: &str| {
        listed_in(&host, &fixture.repo())
            .into_iter()
            .find(|thread| thread.id == id)
            .map(|thread| thread.signals.side_chat_of)
    };

    let unused = fresh_thread();
    session.side_chat(unused.clone()).expect("a side chat");
    until(|| side_chat_of(&unused) == Some(Some(parent.clone())));
    assert!(project.delete_unused(unused.clone()).expect("closed"));
    until(|| side_chat_of(&unused).is_none());

    let asked = fresh_thread();
    session.side_chat(asked.clone()).expect("a side chat");
    let side = project.open(asked.clone()).expect("opened");
    side.send(
        "append aside".to_owned(),
        false,
        BridgeOutgoing::default(),
        false,
        false,
    )
    .expect("sent");
    assert!(!project.delete_unused(asked.clone()).expect("closed"));
    assert!(side_chat_of(&asked).is_some());
    until(|| {
        side.turns()
            .expect("the turns")
            .iter()
            .any(|t| t.prompt == "append aside" && t.status == BridgeTurnStatus::Completed)
    });
    session
        .send(
            "append after".to_owned(),
            false,
            BridgeOutgoing {
                threads: vec![BridgeThreadReference {
                    environment: host.environment_id().expect("the environment"),
                    thread: asked,
                    title: "Side chat".to_owned(),
                }],
                ..BridgeOutgoing::default()
            },
            false,
            false,
        )
        .expect("a message with the side chat added");
    until(|| {
        session
            .turns()
            .expect("the turns")
            .iter()
            .any(|t| t.prompt.contains("append after") && t.status == BridgeTurnStatus::Completed)
    });
    stop(service);
}

struct Ends(mpsc::Sender<()>);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

fn holding<T>(ends: Ends) -> impl FnMut(T) -> bool + Send + 'static {
    move |_| {
        let _ = &ends;
        true
    }
}

#[test]
fn follows_end_when_replaced_stopped_or_their_session_or_checkout_drops() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let session = begin(&project, "append first");
    follow_turns(&session, 1);
    let git = project.git();
    let (sender, ended) = mpsc::channel();
    let end = |what: &str| {
        ended
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("the {what} ends"))
    };

    session.servers_subscribe().expect("the servers");
    session
        .servers_with(holding(Ends(sender.clone())))
        .expect("the servers follow");
    session.servers_subscribe().expect("the servers");
    session
        .servers_with(holding(Ends(sender.clone())))
        .expect("the servers follow");
    end("replaced servers follow");
    session.servers_stop();
    end("stopped servers follow");
    session.servers_subscribe().expect("the servers reopen");
    session
        .servers_with(holding(Ends(sender.clone())))
        .expect("the servers follow again");

    session.lineage_subscribe().expect("the lineage");
    session
        .lineage_with(holding(Ends(sender.clone())))
        .expect("the lineage follows");
    session.lineage_subscribe().expect("the lineage");
    session
        .lineage_with(holding(Ends(sender.clone())))
        .expect("the lineage follows");
    end("replaced lineage follow");

    let first = session.subscribe().expect("the first subscription");
    session
        .events_with(first.id, holding(Ends(sender.clone())))
        .expect("the first subscription streams");
    let second = session.subscribe().expect("the second subscription");
    session
        .events_with(second.id, holding(Ends(sender.clone())))
        .expect("the second subscription streams");
    end("replaced Chat stream");

    session.lineage_stop();
    end("stopped lineage follow");
    session.events_stop();
    end("stopped Chat stream");

    session.automations_with(1, holding(Ends(sender.clone())));
    git.watch_with(holding(Ends(sender.clone())))
        .expect("the status watch");
    session.automations_stop(1);
    end("stopped scheduled tasks follow");
    git.watch_stop();
    end("stopped status watch");

    session.automations_with(2, holding(Ends(sender.clone())));
    session.lineage_subscribe().expect("the lineage");
    session
        .lineage_with(holding(Ends(sender.clone())))
        .expect("the lineage follows");
    git.watch_with(holding(Ends(sender)))
        .expect("the status watch");
    drop(session);
    for section in ["servers follow", "scheduled tasks follow", "lineage follow"] {
        end(section);
    }
    drop(git);
    end("status watch");
    stop(service);
}

fn queued_behind_a_running_turn(project: &AgentProject, prompt: &str) -> AgentSession {
    let session = begin(project, "wait");
    session
        .send(
            prompt.to_owned(),
            false,
            BridgeOutgoing::default(),
            false,
            false,
        )
        .expect("queued");
    until(|| {
        session
            .turns()
            .expect("the turns")
            .get(1)
            .is_some_and(|t| t.status == BridgeTurnStatus::Queued)
    });
    session
}

#[test]
fn a_session_queues_edits_cancels_and_stops_turns_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());

    let cancelled = queued_behind_a_running_turn(&project, "append doomed");
    cancelled.cancel_queued(2).expect("cancelled");
    until(|| {
        cancelled
            .turns()
            .expect("the turns")
            .get(1)
            .is_some_and(|t| t.status == BridgeTurnStatus::Aborted)
    });
    cancelled.stop().expect("stopped");
    until(|| cancelled.turns().expect("the turns")[0].status == BridgeTurnStatus::Aborted);

    let edited = queued_behind_a_running_turn(&project, "append queued");
    edited
        .edit_queued(2, "append edited".to_owned())
        .expect("edited");
    until(|| {
        edited
            .turns()
            .expect("the turns")
            .get(1)
            .is_some_and(|t| t.prompt == "append edited" && t.status == BridgeTurnStatus::Queued)
    });
    send(&edited, "append next");
    let queue = |order: &[i64]| {
        until(|| {
            edited
                .turns()
                .unwrap()
                .into_iter()
                .filter(|turn| turn.status == BridgeTurnStatus::Queued)
                .map(|turn| turn.number)
                .eq(order.iter().copied())
        })
    };
    queue(&[2, 3]);
    edited.move_queued(3, Some(2)).unwrap();
    queue(&[3, 2]);
    edited.cancel_queued(2).unwrap();
    queue(&[3]);
    edited.stop().expect("stopped");
    until(|| edited.turns().expect("the turns")[0].status == BridgeTurnStatus::Aborted);

    let sent = queued_behind_a_running_turn(&project, "append now");
    assert_eq!(
        sent.send_queued_now(9).unwrap_err(),
        "Turn 9 is not queued."
    );
    sent.stop().expect("stopped");
    assert!(
        sent.context().expect("the context").is_none(),
        "the agent reports no window"
    );
    assert!(sent.dismiss("no such request".to_owned()).is_err());
    assert!(
        sent.answer("no such request".to_owned(), Vec::new())
            .is_err()
    );

    let unsupported = project.start(BridgeNewSession {
        permissions: BridgePermissions::Supervised,
        ..new_session(fresh_thread(), "never start this")
    });
    assert!(
        unsupported
            .err()
            .is_some_and(|error| error.contains("new configuration"))
    );
    let asked = project
        .start(BridgeNewSession {
            base: Some("main".to_owned()),
            ..new_session(fresh_thread(), "append first")
        })
        .expect("session starts");
    follow_turns(&asked, 1);
    asked.set_model(scripted()).expect("model set");
    assert_eq!(
        asked.permissions().expect("the permissions"),
        Some(BridgePermissions::FullAccess)
    );
    let operator_change = |mode| {
        crate::api::session::run(asked.thread.set_permissions(mode)).unwrap();
        until(|| {
            asked.permissions().unwrap() == Some(crate::api::agents::bridge_permissions(mode))
        });
    };
    operator_change(meta_harness_core::Permissions::Supervised);
    crate::api::session::run(async {
        let operator =
            meta_harness_core::remote::Host::connect(&fixture.home(), "operator").await?;
        let thread = operator
            .project(&fixture.repo())
            .await?
            .open(&asked.id())
            .await?;
        thread.send_with("ask", false, Default::default()).await
    })
    .unwrap();
    follow(&asked, |s| !s.snapshot().unwrap().requests.is_empty());
    let request = asked.snapshot().unwrap().requests.remove(0);
    assert!(request.approval.is_some());
    assert!(
        asked
            .respond(request.id.clone(), "accept".into())
            .unwrap_err()
            .contains("Full Access")
    );
    asked.respond(request.id, "decline".into()).unwrap();
    until(|| asked.turns().unwrap()[1].status == BridgeTurnStatus::Completed);
    for mode in [
        meta_harness_core::Permissions::Supervised,
        meta_harness_core::Permissions::AutoAcceptEdits,
        meta_harness_core::Permissions::Auto,
    ] {
        operator_change(mode);
        let restricted = project.open(asked.id()).unwrap();
        for steer in [false, true] {
            assert!(
                restricted
                    .send(
                        "blocked".into(),
                        steer,
                        BridgeOutgoing::default(),
                        false,
                        false
                    )
                    .unwrap_err()
                    .contains("Full Access")
            );
        }
        assert!(restricted.side_chat(fresh_thread()).is_err());
        assert!(restricted.fork(1, fresh_thread()).is_err());
        assert!(
            restricted
                .retry_setup(1)
                .unwrap_err()
                .contains("Full Access")
        );
        assert!(
            restricted
                .move_queued(2, None)
                .unwrap_err()
                .contains("Full Access")
        );
        assert_eq!(restricted.turns().unwrap().len(), 2);
        assert_eq!(
            restricted.permissions().unwrap(),
            Some(crate::api::agents::bridge_permissions(mode))
        );
    }
    operator_change(meta_harness_core::Permissions::FullAccess);
    let reopened = project.open(asked.id()).expect("reopened");
    assert_eq!(
        reopened.permissions().expect("the permissions"),
        Some(BridgePermissions::FullAccess)
    );
    send(&reopened, "append resumed");
    follow_turns(&reopened, 3);
    stop(service);
}

#[test]
fn git_switches_commits_pulls_pushes_and_initializes_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let repo = fixture.repo();
    fixture.push_to_origin();
    let hook = repo.join(".git").join("hooks").join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho checking the hook\n").expect("hook");
    make_executable(&hook);
    let project = project_at(&host, &repo);
    let git = project.git();

    git.create_branch("feature".to_owned()).expect("branch");
    assert!(
        git.refs("feat".to_owned(), 0, 10)
            .expect("refs")
            .refs
            .iter()
            .any(|r| r.name == "feature" && r.current)
    );
    git.switch("main".to_owned()).expect("switched");
    assert_eq!(
        git.status().expect("status").branch.as_deref(),
        Some("main")
    );
    std::fs::write(repo.join("README.md"), "bridge\nchanged\n").expect("change");
    let uncommitted = BridgeDiffSource {
        kind: BridgeDiffKind::WorkingTree,
        reference: None,
        merge_base: None,
    };
    let listed = git.diff_files(uncommitted, false).expect("changes");
    let [changed] = &listed.files[..] else {
        panic!("one changed file: {listed:?}")
    };
    assert_eq!(changed.path, "README.md");
    let patch = git
        .file_patch(listed.source, changed.clone(), false)
        .expect("patch");
    assert!(patch.lines.text.ends_with("changed") && !patch.cut);
    assert_eq!(git.pull().expect("pulled").len(), 2);

    let (sender, receiver) = mpsc::channel();
    git.run_with(
        GitAction::CommitPush,
        Some("Change the readme".to_owned()),
        None,
        false,
        move |step| sender.send(step).is_ok(),
    )
    .expect("runs");
    let steps: Vec<_> = receiver.iter().map(|step| step.unwrap()).collect();
    assert!(
        steps.iter().any(|s| s.kind == BridgeGitProgressKind::Phase),
        "the phases stream: {steps:?}"
    );
    assert!(
        steps
            .iter()
            .any(|s| s.kind == BridgeGitProgressKind::Output && s.text.contains("checking")),
        "the hook's output streams: {steps:?}"
    );
    assert_eq!(
        steps.last().map(|s| s.kind),
        Some(BridgeGitProgressKind::Finished),
        "{steps:?}"
    );
    let pushed = git.status().expect("status");
    assert!(pushed.upstream && pushed.ahead == 0 && pushed.changes.is_empty());

    let (sender, receiver) = mpsc::channel();
    git.run_with(
        GitAction::CreatePullRequest,
        None,
        None,
        false,
        move |step| sender.send(step).is_ok(),
    )
    .expect("runs");
    let steps: Vec<_> = receiver.iter().map(|step| step.unwrap()).collect();
    assert_eq!(
        steps.last().map(|s| s.kind),
        Some(BridgeGitProgressKind::Failed),
        "a remote that is no hosting provider cannot open a pull request: {steps:?}"
    );

    assert!(git.resolve_pull_request("#1".to_owned()).is_err());
    assert!(git.check_out_pull_request("#1".to_owned(), false).is_err());
    assert!(git.pull_request_files(1, None).is_err());
    assert!(git.pull_request_activity(1).is_err());
    for verdict in [
        ReviewVerdict::Comment,
        ReviewVerdict::Approve,
        ReviewVerdict::RequestChanges,
    ] {
        assert!(
            git.submit_pull_request_review(1, verdict, "Hi".to_owned(), Vec::new(), None)
                .is_err()
        );
    }
    assert!(git.comment_on_pull_request(1, "Hi".to_owned()).is_err());

    let plain = fixture.0.0.join("plain");
    std::fs::create_dir(&plain).expect("folder");
    let root = plain.to_string_lossy().into_owned();
    let plain = host.git(root.clone()).expect("the folder's Git");
    assert!(!plain.status().expect("status").repository);
    plain.init().expect("initialized");
    assert!(plain.status().expect("status").repository);
    assert!(
        !host
            .host_projects()
            .expect("projects")
            .iter()
            .any(|project| project.root == root),
        "reading a folder's Git adds no T3 project"
    );
    stop(service);
}

#[test]
fn an_export_names_its_folder_by_the_title_without_its_format_characters() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let thread = begin(&project, "append first");
    follow_turns(&thread, 1);
    project
        .rename(thread.id(), "Plan<U+200B>x".to_owned())
        .expect("renamed");
    until(|| thread.title().expect("the title") == "Plan<U+200B>x");
    let downloads = fixture.0.0.join("Downloads");
    std::fs::create_dir_all(&downloads).expect("downloads");
    let folder = thread
        .export_record_to(&downloads, "host", "2026-11-15")
        .expect("exported");
    assert_eq!(
        folder.file_name().and_then(|name| name.to_str()),
        Some("Planx – record 2026-11-15")
    );
    stop(service);
}

fn project_at(host: &AgentHost, folder: &Path) -> AgentProject {
    host.project(folder.to_string_lossy().into_owned())
        .expect("project")
}

fn listed_in(host: &AgentHost, folder: &Path) -> Vec<BridgeThreadSummary> {
    let _listing = super::LISTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = folder.to_string_lossy().into_owned();
    host.threads()
        .expect("threads")
        .into_iter()
        .filter(|listed| listed.root == root)
        .map(|listed| listed.thread)
        .collect()
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("mode");
}

#[cfg(not(unix))]
fn make_executable(_: &Path) {}

#[test]
fn a_thread_has_no_machine_to_move_to_until_one_is_linked() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let thread = begin(&project, "append first");
    follow_turns(&thread, 1);
    assert_eq!(host.automation_transfer_handoff(thread.id()).unwrap(), None);
    assert_eq!(
        host.automation_transfer_job(thread.id(), "missing".into())
            .unwrap(),
        None
    );
    assert_eq!(
        host.automation_transfer_status(thread.id(), "missing".into())
            .unwrap(),
        None
    );
    assert!(thread.handoff_options().expect("the options").is_empty());
    assert!(thread.snapshot().expect("the snapshot").handoff.is_none());
    assert!(
        thread
            .handoff_start("no-such-machine".to_owned(), None, None)
            .is_err(),
        "a move to a machine that is not linked is refused"
    );
    stop(service);
}

#[test]
fn a_preview_opens_its_port_on_this_computer_and_refuses_a_busy_or_zero_one() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let thread = begin(&project, "append first");
    follow_turns(&thread, 1);

    let busy = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = i64::from(busy.local_addr().expect("its address").port());
    let refused = thread
        .preview_open(port)
        .expect_err("a busy port on this computer is refused");
    assert!(refused.contains("not free"), "{refused}");
    assert!(
        thread.preview_open(0).is_err(),
        "port 0 is no port to preview"
    );
    thread
        .preview_close()
        .expect("closing no preview is nothing");

    let mut freed = Some(busy);
    let port = (0..10)
        .find_map(|_| {
            let held = freed
                .take()
                .unwrap_or_else(|| std::net::TcpListener::bind("127.0.0.1:0").expect("a port"));
            let port = i64::from(held.local_addr().expect("its address").port());
            drop(held);
            match thread.preview_open(port) {
                Ok(()) => Some(port),
                Err(taken) if taken.contains("not free") => None,
                Err(error) => panic!("the port opens once it is free: {error}"),
            }
        })
        .expect("a port that another program did not take at once");
    thread
        .preview_open(port)
        .expect("the same port reopens in place");
    thread.preview_close().expect("the preview closes");
    stop(service);
}

#[test]
fn a_late_usage_answer_neither_reverses_a_refusal_nor_recreates_a_removed_provider() {
    let home = Home::new("provider");
    let (service, host) = start(&home.0);
    let id = || "pi_second".to_owned();
    let provider = BridgeNewProvider {
        instance: id(),
        driver: "pi".into(),
        name: Some("Second".into()),
        home: None,
        shadow_home: None,
    };
    let listed = || {
        host.provider_statuses()
            .unwrap()
            .into_iter()
            .find(|p| p.instance == id())
    };
    host.add_provider(provider.clone()).unwrap();
    let duplicate = host.add_provider(provider).unwrap_err();
    assert!(duplicate.contains("already exists"), "{duplicate}");
    host.add_provider_model(id(), "custom".into()).unwrap();
    assert!(host.answer_usage_access(id(), false).unwrap());
    host.set_provider_enabled(id(), false).unwrap();
    assert!(!host.answer_usage_access(id(), true).unwrap());
    let disabled = listed().unwrap();
    assert!(!disabled.enabled && disabled.removable);
    assert_eq!(disabled.usage_access, Some(false));
    assert_eq!(disabled.custom_models.unwrap(), ["custom"]);

    host.change_usage_access(id(), true).unwrap();
    host.remove_provider_model(id(), "custom".into()).unwrap();
    let changed = listed().unwrap();
    assert_eq!(changed.usage_access, Some(true));
    assert!(changed.custom_models.unwrap().is_empty());
    host.remove_provider(id()).unwrap();
    let gone = host.answer_usage_access(id(), true).unwrap_err();
    assert!(gone.contains("no provider"), "{gone}");
    assert!(listed().is_none());
    stop(service);
}

#[test]
fn editing_a_quota_source_keeps_its_identity_and_removing_it_prevents_a_reset() {
    use meta_harness_core::LimitSourceKind::Http;

    let home = Home::new("quota");
    let (service, host) = start(&home.0);
    let save = |label: &str, url: &str| {
        host.add_limit_source(Http, Some(label.into()), url.into(), String::new())
    };
    assert!(save("Local", "file:///quota").unwrap_err().contains("http"));
    assert!(host.limit_sources().unwrap().is_empty());
    let local = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/quota", local.local_addr().unwrap());
    save("First", &url).unwrap();
    let id = host.limit_sources().unwrap().remove(0).id;
    save("Research", &url).unwrap();
    let sources = host.limit_sources().unwrap();
    assert_eq!(sources.len(), 1);
    let source = &sources[0];
    assert_eq!(source.id, id);
    assert_eq!(source.label.as_deref(), Some("Research"));
    assert_eq!(&*source.url, url);
    host.remove_limit_source(id.clone()).unwrap();
    assert!(host.limit_sources().unwrap().is_empty());
    let reset = host.use_reset_credit("missing".into(), None, Some(id));
    assert!(reset.is_err());
    stop(service);
}

#[test]
fn a_host_keeps_its_settings_favorites_and_models_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let choice = scripted();

    assert!(
        !host
            .provider_statuses()
            .expect("provider statuses")
            .is_empty()
    );
    let follow = |instance: &str| {
        let (sender, setups) = std::sync::mpsc::channel();
        host.provider_setup_with(instance.to_owned(), move |setup| sender.send(setup).is_ok())
            .expect("the setup is followed");
        setups
            .recv_timeout(STREAM_DEADLINE)
            .expect("the setup in time")
    };
    let sign_in = follow("scripted").expect("a setup").sign_in;
    let sign_in = sign_in.expect("a way to sign in");
    assert!(sign_in.phase == BridgeSignInPhase::Idle && sign_in.step.is_none());
    let instance = || "scripted".to_owned();
    let code = BridgeSignInCode {
        flow: "other".into(),
        step: "prompt".into(),
        asked: BridgePastedBack::Code,
        pasted: String::new(),
    };
    for result in [
        host.accept_sign_in(instance(), code.flow.clone(), code.step.clone()),
        host.cancel_sign_in(instance(), code.flow.clone()),
        host.finish_sign_in(instance(), code),
    ] {
        assert_eq!(
            result.unwrap_err(),
            "Sign-in is in progress in another client."
        );
    }
    host.provider_setup_stop(instance());
    const GONE: &str = "This provider instance is no longer available.";
    assert_eq!(follow("gone").err().as_deref(), Some(GONE));
    assert!(host.install_provider("gone".to_owned()).is_err());
    assert_eq!(
        host.sign_out("gone".to_owned()).err().as_deref(),
        Some(GONE)
    );
    host.provider_setup_stop("never followed".to_owned());
    until(|| locked(&host.provider_setups).is_empty());
    let watch = || {
        let (sender, setups) = mpsc::channel();
        host.provider_setup_with("scripted".to_owned(), move |setup| {
            sender.send(setup).is_ok()
        })
        .expect("the setup is followed");
        let first = setups.recv_timeout(STREAM_DEADLINE);
        first.expect("the setup in time").expect("a setup");
        setups
    };
    let ended = Err(mpsc::RecvTimeoutError::Disconnected);
    let (first, second) = (watch(), watch());
    assert_eq!(first.recv_timeout(STREAM_DEADLINE).map(drop), ended);
    assert_eq!(locked(&host.provider_setups).len(), 1);
    host.provider_setup_stop("scripted".to_owned());
    assert_eq!(second.recv_timeout(STREAM_DEADLINE).map(drop), ended);
    assert!(locked(&host.provider_setups).is_empty());
    host.catalog(
        fixture.repo().to_string_lossy().into_owned(),
        "scripted".to_owned(),
        BridgeSetChoice::no_set(),
        BridgeToolChanges::default(),
    )
    .expect("the provider's catalog");

    host.update_host_settings(BridgeHostSettingsPatch {
        worktree_on_merge: Some(true),
        snooze_limited_threads: Some(true),
        ..Default::default()
    })
    .expect("settings saved");
    let settings = host.host_settings().expect("settings");
    assert!(settings.worktree_on_merge && settings.snooze_limited_threads);

    let favorite = BridgeModelFavorite {
        provider: "scripted".to_owned(),
        model: "scripted".to_owned(),
    };
    host.set_favorites(vec![favorite.clone()])
        .expect("favorites saved");
    assert_eq!(host.favorites().expect("favorites"), vec![favorite]);

    host.set_text_generation_model(choice.clone())
        .expect("text generation model saved");
    assert_eq!(
        host.text_generation_model().expect("model"),
        Some(choice.clone())
    );
    host.set_source_control_writer_model(Some(choice.clone()))
        .expect("writer model saved");
    assert_eq!(
        host.source_control_writer_model().expect("writer model"),
        Some(choice.clone())
    );
    host.set_fallback_model(Some(choice.clone()))
        .expect("fallback model saved");
    assert_eq!(
        host.fallback_model().expect("fallback model"),
        Some(choice.clone())
    );
    assert_eq!(host.model_fallback(choice, None).expect("no limit"), None);
    host.set_source_control_writer_model(None)
        .expect("writer model cleared");
    assert_eq!(
        host.source_control_writer_model().expect("writer model"),
        None
    );
    stop(service);
}

#[test]
fn a_session_reads_searches_attaches_and_drives_a_terminal_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let thread = begin(&project, "append first");
    follow_turns(&thread, 1);

    let listing = thread.files_list(None).expect("the checkout lists");
    assert!(
        listing
            .entries
            .iter()
            .any(|entry| entry.path == "README.md" && !entry.directory)
    );
    let file = thread
        .files_read("README.md".to_owned())
        .expect("the file reads");
    assert_eq!(file.text, "bridge\n");
    let found = thread
        .files_search("bridge".to_owned(), 10, false, false, false)
        .expect("the search runs");
    assert_eq!(found.matches.len(), 1);
    assert_eq!(found.matches[0].path, "README.md");

    let attachment = host
        .upload_attachment(
            BridgeAttachmentKind::File,
            "notes.txt".to_owned(),
            "text/plain".to_owned(),
            b"hello".to_vec(),
        )
        .expect("the attachment uploads");
    assert_eq!(attachment.name, "notes.txt");
    host.discard_attachment(attachment.id)
        .expect("the attachment is discarded");

    let (sender, changed) = std::sync::mpsc::channel();
    host.thread_changes_with(move |event| sender.send(event.kind).is_ok())
        .expect("the thread changes open");
    project
        .change_thread(thread.id(), BridgeThreadChange::Pin)
        .expect("the thread is pinned");
    assert_eq!(
        changed.recv_timeout(Duration::from_secs(20)),
        Ok(BridgeEventKind::ThreadsChanged)
    );
    host.thread_changes_stop();

    let (sender, noticed) = std::sync::mpsc::channel();
    host.notices_with(move |notices| sender.send(notices).is_ok())
        .expect("the notices open");
    noticed
        .recv_timeout(Duration::from_secs(20))
        .expect("the host tells its notices at once");
    host.notices_stop();

    let matches = host
        .search_threads("append".to_owned())
        .expect("the search");
    assert!(matches.iter().any(|found| found.thread_id == thread.id()));
    thread.repositories().expect("repositories");
    thread.project_scripts().expect("project scripts");

    thread
        .terminal_open("main".to_owned(), 80, 24)
        .expect("the terminal opens");
    assert_eq!(thread.terminals().expect("terminals"), ["main"]);
    thread
        .terminal_write("main".to_owned(), "true\n".to_owned())
        .expect("input is written");
    thread
        .terminal_resize("main".to_owned(), 100, 30)
        .expect("the terminal resizes");
    thread
        .terminal_close("main".to_owned())
        .expect("the terminal closes");
    stop(service);
}

#[test]
fn a_project_renames_pins_and_snoozes_its_threads_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let thread = begin(&project, "append first");
    follow_turns(&thread, 1);
    let id = thread.id();

    project
        .rename(id.clone(), "Renamed thread".to_owned())
        .expect("renamed");
    assert!(
        listed_in(&host, &fixture.repo())
            .iter()
            .any(|listed| listed.id == id && listed.title == "Renamed thread")
    );

    project
        .change_thread(id.clone(), BridgeThreadChange::Pin)
        .expect("pinned");
    assert!(
        listed_in(&host, &fixture.repo())
            .iter()
            .any(|listed| listed.id == id && listed.placement.pinned)
    );
    project
        .change_thread(id.clone(), BridgeThreadChange::Unpin)
        .expect("unpinned");

    project
        .snooze_thread(id.clone(), 4_102_444_800_000)
        .expect("snoozed");
    assert!(
        listed_in(&host, &fixture.repo())
            .iter()
            .any(|listed| listed.id == id
                && listed.placement.snoozed_until_ms == Some(4_102_444_800_000))
    );
    project
        .change_thread(id.clone(), BridgeThreadChange::Unsnooze)
        .expect("woken");

    thread.visit().expect("visited");
    thread.editors().expect("the editors");
    thread.host_resources().expect("the host load");
    stop(service);
}

#[test]
fn a_session_lists_its_servers_automations_lineage_and_usage_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let project = project_at(&host, &fixture.repo());
    let thread = begin(&project, "append first");
    follow_turns(&thread, 1);

    assert!(
        thread
            .servers_subscribe()
            .expect("the local servers")
            .is_empty()
    );
    let (tasks, listed) = mpsc::channel();
    thread.automations_with(1, move |list| tasks.send(list).is_ok());
    assert_eq!(listed.recv().expect("the automations"), Ok(vec![]));
    thread.lineage_subscribe().expect("the lineage");
    thread.usage_limits().expect("the usage limits");
    assert!(
        thread.stop_subagent("no-such-subagent".to_owned()).is_err(),
        "a subagent that no longer exists is refused"
    );
    stop(service);
}

#[test]
fn a_host_adds_clones_compares_and_configures_its_projects_through_the_bridge() {
    let fixture = Fixture::new();
    let (service, host) = host(&fixture);
    let repo = fixture.repo().to_string_lossy().into_owned();

    let added = host
        .add_host_project(repo.clone())
        .expect("the project is added");
    assert_eq!(added.root, repo);
    assert!(
        host.host_projects()
            .expect("projects")
            .iter()
            .any(|project| project.root == repo)
    );
    assert!(
        host.git_projects().expect("Git projects").is_empty(),
        "a folder without a remote is no Git project"
    );
    let hosted = fixture.0.0.join("hosted");
    std::fs::create_dir(&hosted).expect("folder");
    git(&hosted, &["init", "-q", "-b", "main"]);
    git(
        &hosted,
        &["remote", "add", "origin", "git@github.com:owner/hosted.git"],
    );
    let hosted = hosted.to_string_lossy().into_owned();
    host.add_host_project(hosted.clone())
        .expect("the hosted project is added");
    let roots: Vec<String> = host
        .git_projects()
        .expect("Git projects")
        .into_iter()
        .map(|project| project.root)
        .collect();
    assert_eq!(roots, [hosted]);

    fixture.push_to_origin();
    let clone = fixture.0.0.join("clone");
    host.clone_host_project(
        fixture
            .0
            .0
            .join("remote.git")
            .to_string_lossy()
            .into_owned(),
        clone.to_string_lossy().into_owned(),
    )
    .expect("the project is cloned");
    assert!(clone.join("README.md").is_file());

    let changes = host.configuration_changes(&host).expect("the comparison");
    assert!(changes.changes().is_empty());
    host.bring_configuration(&host, &changes)
        .expect("nothing to bring");

    assert!(
        host.project_settings(repo.clone())
            .expect("the project's settings")
            .actions
            .is_empty()
    );
    host.update_project_settings(
        repo.clone(),
        BridgeProjectSettingsPatch {
            actions: Some(vec![ProjectScriptConfig {
                id: "lint".to_owned(),
                name: "Lint".to_owned(),
                command: "make lint".to_owned(),
                icon: "lint".to_owned(),
                run_on_worktree_create: false,
                wait_for_setup: false,
                run_on_settle: false,
                stop_on_settle: false,
                preview_url: None,
                auto_open_preview: false,
            }]),
            auto_pull: Some(true),
        },
    )
    .expect("the project settings are saved");
    let saved = host
        .project_settings(repo)
        .expect("the saved project settings");
    assert!(saved.auto_pull);
    assert_eq!(saved.actions[0].command, "make lint");
    stop(service);
}
