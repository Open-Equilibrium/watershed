use super::deleted::{are, starting};
use super::handoff::{
    LARGE, answer_lost, depart, depart_by_t3, departed, departing_bot, destination_at, finished,
    gives_all, gone, hiring_thread, in_t3, moved_once, point_at, store, tried, unfinished,
    without_sets,
};
use super::leftover::{signal, t3_pid};
use super::*;
use meta_harness_core::{TaskChange, UnfinishedMove};

const SETS: usize = 0;
const EMPTY: usize = 1;
const OPEN: usize = 2;
const NAMES: [&str; 3] = ["sets", "empty", "open"];
const NOWHERE: &str = "ws://127.0.0.1:1";

struct Place {
    home: PathBuf,
    repo: PathBuf,
    url: String,
    environment: String,
    service: Option<Service>,
    host: remote::Host,
}

impl Place {
    async fn new(dir: &Path, name: &str, repo: PathBuf) -> Self {
        let home = dir.join(name);
        let (service, host) = start_service(&home).await;
        let port = remote_on_free(&host).await;
        host.project(&repo).await.unwrap();
        Self {
            url: format!("ws://127.0.0.1:{port}"),
            environment: host.environment_id().await.unwrap(),
            service: Some(service),
            home,
            repo,
            host,
        }
    }

    async fn restart(&mut self) {
        self.service.take().unwrap().stop().await;
        self.freed().await;
        let (service, host) = start_service(&self.home).await;
        (self.service, self.host) = (Some(service), host);
    }

    async fn freed(&self) {
        let lock = std::fs::File::open(self.home.join("service.lock")).unwrap();
        let free = tokio::time::timeout(Duration::from_secs(30), async {
            while lock.try_lock().is_err() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        free.await.expect("the ended service lets go of its home");
    }

    fn store(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.home.join("meta-harness.sqlite")).unwrap()
    }

    fn reach(&self, other: &Self, address: &str) {
        let sql = "UPDATE host_link SET address = ?1 WHERE environment = ?2";
        let to = [address, other.environment.as_str()];
        assert_eq!(self.store().execute(sql, to).unwrap(), 1);
    }

    fn told_where_t3_is(&self, other: &Self) {
        let t3 = rusqlite::Connection::open(self.home.join("t3/userdata/statev2.sqlite")).unwrap();
        let sql = "UPDATE peer_environment_links SET urls_json = ?1 WHERE environment_id = ?2";
        let to = [
            json!([t3_session(&other.home).0]).to_string(),
            other.environment.clone(),
        ];
        assert_eq!(t3.execute(sql, to).unwrap(), 1);
    }

    fn refuse_agents(&self, refuse: bool) {
        let store = self.store();
        let trigger = "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile
             BEGIN SELECT RAISE(ABORT, 'refused'); END;";
        let drop = "DROP TRIGGER IF EXISTS refuse_agent;";
        store.execute_batch(drop).unwrap();
        if refuse {
            store.execute_batch(trigger).unwrap();
        }
    }

    async fn open(&self, thread: &str) -> remote::Thread {
        let project = self.host.project(&self.repo).await.unwrap();
        settle("the thread opens", async || project.open(thread).await.ok()).await
    }

    async fn unfinished(&self) -> Vec<UnfinishedMove> {
        self.host.unfinished_moves().await.unwrap()
    }

    async fn started_in_t3(&self) -> String {
        self.started_in_t3_as("in-t3").await
    }

    async fn started_in_t3_as(&self, command: &str) -> String {
        let shell = t3_call(&self.home, "orchestration.subscribeShell", json!({})).await;
        let thread = format!("thread-{:0<24}", hex(command));
        let asked = json!({"commandId": command, "threadId": thread, "title": "Go",
            "projectId": shell["snapshot"]["projects"][0]["id"],
            "modelSelection": {"instanceId": model().instance, "model": model().model},
            "runtimeMode": "full-access", "interactionMode": "default",
            "workspaceStrategy": {"type": "worktree", "baseRef": "main"},
            "initialMessage": {"text": "Go", "attachments": []}});
        t3_call(&self.home, "orchestration.launchThread", asked).await;
        wait(&self.open(&thread).await, completed(1)).await;
        thread
    }

    async fn delete(&self, thread: &str) {
        let project = self.host.project(&self.repo).await.unwrap();
        let threads = project.threads().await.unwrap();
        let listed = threads.iter().find(|listed| listed.id == thread).unwrap();
        project.delete(listed, false).await.unwrap();
    }

    async fn on(&self, thread: &str) -> Vec<String> {
        let switched = overrides(&self.open(thread).await).await;
        let settings = &t3_call(&self.home, "server.getConfig", json!({})).await["settings"];
        let on = |(name, server): (&String, &serde_json::Value)| {
            let on = switched.get(name).unwrap_or(&server["enabled"]);
            (*on == true).then(|| name.clone())
        };
        let servers = settings["mcpServers"].as_object().into_iter().flatten();
        servers.filter_map(on).collect()
    }
}

fn hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

async fn three(dir: &Path) -> [Place; 3] {
    places(dir, [SETS, EMPTY, OPEN]).await
}

async fn places<const N: usize>(dir: &Path, kinds: [usize; N]) -> [Place; N] {
    let (origin, url) = shared_remote(dir);
    let starts = kinds.map(|kind| {
        let name = NAMES[kind];
        let repo = clone_project(dir, &origin, &url, &format!("repo-{name}"));
        Place::new(dir, name, repo)
    });
    let places = futures_util::future::join_all(starts).await;
    for from in 0..N {
        for to in (0..N).filter(|to| *to != from) {
            let code = invite(&places[to].host, ClientKind::Host, Access::FullAccess).await;
            let access = Some(Access::FullAccess);
            let linking = places[from].host.host_add(&places[to].url, &code, access);
            linking.await.unwrap();
            let names = "UPDATE host_link SET name = ?1 WHERE environment = ?2";
            let named = [NAMES[kinds[to]], &places[to].environment];
            places[from].store().execute(names, named).unwrap();
        }
    }
    for (place, kind) in places.iter().zip(kinds) {
        match kind {
            SETS => apply_sets(&place.host, "w1", both_sets()).await,
            OPEN => without_sets(&place.host).await,
            _ => {}
        }
    }
    places.try_into().unwrap_or_else(|_| unreachable!())
}

fn both_sets() -> Vec<CapabilitySet> {
    vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])]
}

fn hiring_bot(repo: &Path) -> NewAgent {
    NewAgent {
        set: SetChoice::Id("hiring".to_owned()),
        ..news_bot(repo)
    }
}

async fn moved_by_t3(from: &Place, to: &Place, thread: &str) -> String {
    let opened = from.open(thread).await;
    let payload = json!({"threadId": thread, "environmentId": to.environment});
    t3_call(&from.home, "threadHandoff.start", payload).await;
    departed(&wait(&opened, |s| departed(s).is_some()).await).unwrap()
}

async fn moved(from: &Place, to: &Place, thread: &str) -> Result<String, String> {
    let opened = from.open(thread).await;
    let started = opened.handoff_start(&to.environment, None, None).await;
    started.map(drop)?;
    Ok(departed(&wait(&opened, |s| departed(s).is_some()).await).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_travel_on_from_a_host_that_uses_no_sets() {
    let dir = tempdir::Dir::new();
    let [sets, empty, open] = &three(dir.path()).await;
    let project = sets.host.project(&sets.repo).await.unwrap();
    let thread = hiring_thread(&project).await;
    let there = moved(sets, empty, thread.id()).await.unwrap();
    settle("the source forgets the set", async || {
        let sql = "SELECT count(*) FROM thread_set WHERE thread = ?1";
        let kept: i64 = sets
            .store()
            .query_row(sql, [thread.id()], |row| row.get(0))
            .unwrap();
        (kept == 0).then_some(())
    })
    .await;
    assert_refused(
        moved(empty, open, &there).await,
        "uses no capability sets, so the limits of this thread would not hold there",
    );
    moved_by_t3(empty, open, &there).await;
    let left = unfinished(&empty.host, &there).await;
    assert!(left.limited && left.agent.is_none(), "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_arrives_for_a_thread_that_moved_on_goes_after_it() {
    let dir = tempdir::Dir::new();
    let [sets, empty, open] = &three(dir.path()).await;
    let created = sets.host.agent_create(hiring_bot(&sets.repo)).await;
    let thread = created.unwrap().thread;
    wait(&sets.open(&thread).await, completed(1)).await;
    empty.refuse_agents(true);
    let there = moved(sets, empty, &thread).await.unwrap();
    unfinished(&sets.host, &thread).await;
    apply_sets(&open.host, "w1", both_sets()).await;
    let last = moved_by_t3(empty, open, &there).await;
    empty.refuse_agents(false);
    sets.host.finish_move(&thread).await.unwrap();
    settle("the agent is where its thread is", async || {
        let agents = open.host.agents().await.unwrap();
        (agents.first()?.thread == last).then_some(())
    })
    .await;
    for place in [sets, empty, open] {
        finished(&place.host).await;
    }
    assert!(sets.host.agents().await.unwrap().is_empty());
    assert!(empty.host.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_came_back_is_another_one_and_its_agent_and_set_follow_it() {
    let dir = tempdir::Dir::new();
    let [sets, empty, open] = &three(dir.path()).await;
    let created = sets.host.agent_create(hiring_bot(&sets.repo)).await;
    let thread = created.unwrap().thread;
    wait(&sets.open(&thread).await, completed(1)).await;
    for place in [empty, open] {
        apply_sets(&place.host, "w1", both_sets()).await;
    }
    empty.refuse_agents(true);
    let there = moved_by_t3(sets, empty, &thread).await;
    unfinished(&sets.host, &thread).await;
    let back = moved_by_t3(empty, sets, &there).await;
    assert_ne!(back, thread);
    assert_eq!(
        sets.host.automation_transfer_handoff(&back).await.unwrap(),
        None
    );
    let again = json!({"threadId": thread, "environmentId": open.environment});
    let home = sets.home.clone();
    let started = async move { t3_call(&home, "threadHandoff.start", again).await };
    let refused = tokio::spawn(started).await.unwrap_err().into_panic();
    let refused = refused.downcast::<String>().unwrap();
    assert!(refused.contains("move is already departed"), "{refused}");
    let last = moved_by_t3(sets, open, &back).await;
    let left = unfinished(&sets.host, &thread).await;
    assert_eq!(left.arrived_as, there);
    empty.refuse_agents(false);
    sets.host.finish_move(&thread).await.unwrap();
    settle("the agent is where its thread is", async || {
        let agents = open.host.agents().await.unwrap();
        (agents.first()?.thread == last).then_some(())
    })
    .await;
    for place in [sets, empty, open] {
        finished(&place.host).await;
    }
    let hiring = ThreadSet::Id("hiring".to_owned());
    on_set(&open.open(&last).await, hiring, &["beta"]).await;
    assert!(sets.host.agents().await.unwrap().is_empty());
    assert!(empty.host.agents().await.unwrap().is_empty());
}

async fn trying(host: &remote::Host, thread: &str) -> UnfinishedMove {
    settle("the waiting move is told", async || {
        let moves = host.unfinished_moves().await.unwrap().into_iter();
        moves
            .filter(|left| left.trying && !left.reason.is_empty())
            .find(|left| left.thread == thread)
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_waits_for_the_other_host_is_told_until_it_arrives() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let address: String = store(dir.path(), "a")
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    point_at(dir.path(), NOWHERE);
    let id = depart_by_t3(dir.path(), &link, &thread).await;
    let waits = trying(a, thread.id()).await;
    assert_eq!(waits.agent.as_deref(), Some("news-bot"));
    let removed = a.agent_remove("news-bot").await;
    assert_refused(removed, "news-bot is moving to ");
    point_at(dir.path(), &address);
    moved_once(a, &link.b.1, &id).await;
    finished(a).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn try_again_ends_the_pause_of_a_move_that_waits() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let mut tries = destination_at(dir.path(), true).await;
    depart_by_t3(dir.path(), &link, &thread).await;
    tried(&mut tries).await;
    trying(a, thread.id()).await;
    let mut within = async |time| tokio::time::timeout(time, tries.recv()).await.is_ok();
    while within(Duration::from_millis(4500)).await {}
    a.finish_move(thread.id()).await.unwrap();
    assert!(
        within(Duration::from_secs(2)).await,
        "the pause is 8 s or more by now"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_try_whose_answer_is_lost_is_told_until_the_agent_arrived() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let there = store(dir.path(), "b");
    let refuse = "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile
         BEGIN SELECT RAISE(ABORT, 'refused'); END;";
    there.execute_batch(refuse).unwrap();
    let id = depart(&link, &thread).await;
    unfinished(a, thread.id()).await;
    there.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    let notes = a.agents().await.unwrap()[0].memory.join("notes.md");
    std::fs::write(&notes, "x".repeat(LARGE)).unwrap();
    let address: String = store(dir.path(), "a")
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let lossy = format!("ws://{}", listener.local_addr().unwrap());
    point_at(dir.path(), &lossy);
    a.finish_move(thread.id()).await.unwrap();
    answer_lost(listener, address.clone(), b, true).await;
    settle("the lost answer is the reason", async || {
        let waits = trying(a, thread.id()).await;
        (!waits.reason.contains("refused'") && waits.reason != "refused").then_some(())
    })
    .await;
    let removed = a.agent_remove("news-bot").await;
    assert_refused(removed, "news-bot is moving to ");
    trying(a, thread.id()).await;
    point_at(dir.path(), &address);
    moved_once(a, b, &id).await;
    finished(a).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_removed_after_its_move_failed_leaves_no_unfinished_move() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let refuse = "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile
         BEGIN SELECT RAISE(ABORT, 'refused'); END;";
    store(dir.path(), "b").execute_batch(refuse).unwrap();
    depart(&link, &thread).await;
    unfinished(a, thread.id()).await;
    a.agent_remove("news-bot").await.unwrap();
    assert_eq!(a.unfinished_moves().await.unwrap(), []);
}

fn end_t3_while_an_agent_arrives(home: &Path) -> tokio::task::JoinHandle<()> {
    let store = rusqlite::Connection::open(home.join("meta-harness.sqlite")).unwrap();
    let slow = "CREATE TRIGGER slow_agent BEFORE INSERT ON agent_profile BEGIN SELECT (
         WITH RECURSIVE count(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM count WHERE n < 3000000)
         SELECT max(n) FROM count); END";
    store.execute_batch(slow).unwrap();
    store.busy_timeout(Duration::from_millis(300)).unwrap();
    let t3 = t3_pid(home);
    tokio::task::spawn_blocking(move || {
        while store.execute_batch("BEGIN IMMEDIATE; ROLLBACK").is_ok() {
            std::thread::sleep(Duration::from_millis(5));
        }
        signal("-KILL", &t3);
        store.busy_timeout(Duration::from_secs(60)).unwrap();
        store.execute_batch("DROP TRIGGER slow_agent").unwrap();
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_arrived_is_not_refused_when_t3_ended_meanwhile() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let ends = end_t3_while_an_agent_arrives(&dir.path().join("b"));
    depart(&link, &thread).await;
    ends.await.unwrap();
    let a = &link.a.1;
    settle("the agent leaves its source", async || {
        let left = a.unfinished_moves().await.unwrap();
        assert!(left.iter().all(|left| left.trying), "{left:?}");
        a.agents().await.unwrap().is_empty().then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_never_had_a_set_brings_that_along_or_is_told() {
    let dir = tempdir::Dir::new();
    let [sets, open] = &places(dir.path(), [SETS, OPEN]).await;
    let thread = sets.started_in_t3().await;
    assert_eq!(sets.on(&thread).await, [""; 0]);
    let there = moved_by_t3(sets, open, &thread).await;
    let left = unfinished(&sets.host, &thread).await;
    assert!(left.limited && left.arrived_as == there, "{left:?}");
    apply_sets(&open.host, "w1", both_sets()).await;
    sets.host.finish_move(&thread).await.unwrap();
    finished(&sets.host).await;
    on_set(&open.open(&there).await, ThreadSet::None, &[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_left_a_host_without_sets_is_not_told_once_it_uses_them() {
    let dir = tempdir::Dir::new();
    let [empty, open] = &mut places(dir.path(), [EMPTY, OPEN]).await;
    let thread = open.started_in_t3().await;
    empty.reach(open, NOWHERE);
    moved_by_t3(open, empty, &thread).await;
    let seen = "SELECT count(*) FROM thread_move WHERE thread = ?1";
    let seen = || {
        open.store()
            .query_row(seen, [&thread], |row| row.get::<_, i64>(0))
    };
    settle("the host saw it leave", async || {
        (seen().unwrap() == 1).then_some(())
    })
    .await;
    apply_sets(&open.host, "w1", both_sets()).await;
    open.reach(empty, NOWHERE);
    open.restart().await;
    let later = open.started_in_t3_as("later").await;
    empty.told_where_t3_is(open);
    moved_by_t3(open, empty, &later).await;
    trying(&open.host, &later).await;
    let left = open.unfinished().await;
    assert!(left.iter().all(|left| left.thread == later), "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_still_arrive_once_the_departed_thread_is_deleted() {
    let dir = tempdir::Dir::new();
    let [sets, open] = &mut places(dir.path(), [SETS, OPEN]).await;
    let project = sets.host.project(&sets.repo).await.unwrap();
    let thread = hiring_thread(&project).await.id().to_owned();
    let there = moved_by_t3(sets, open, &thread).await;
    let before = unfinished(&sets.host, &thread).await;
    sets.delete(&thread).await;
    sets.restart().await;
    assert_eq!(unfinished(&sets.host, &thread).await, before);
    apply_sets(&open.host, "w1", both_sets()).await;
    sets.host.finish_move(&thread).await.unwrap();
    finished(&sets.host).await;
    let hiring = ThreadSet::Id("hiring".to_owned());
    on_set(&open.open(&there).await, hiring, &["beta"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_go_after_the_thread_when_its_agent_stays_once_the_departed_one_is_deleted() {
    let dir = tempdir::Dir::new();
    let [sets, empty] = &places(dir.path(), [SETS, EMPTY]).await;
    let created = sets.host.agent_create(hiring_bot(&sets.repo)).await;
    let thread = created.unwrap().thread;
    wait(&sets.open(&thread).await, completed(1)).await;
    empty.refuse_agents(true);
    apply_sets(&empty.host, "w1", both_sets()).await;
    let there = moved(sets, empty, &thread).await.unwrap();
    unfinished(&sets.host, &thread).await;
    sets.delete(&thread).await;
    let hiring = || ThreadSet::Id("hiring".to_owned());
    on_set(&empty.open(&there).await, hiring(), &["beta"]).await;
    finished(&sets.host).await;
    let next = settle("the agent goes on in a new thread", async || {
        let agents = sets.host.agents().await.unwrap();
        (agents[0].thread != thread).then(|| agents[0].thread.clone())
    })
    .await;
    on_set(&sets.open(&next).await, hiring(), &["beta"]).await;
    assert!(empty.host.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_hold_on_a_host_without_sets_that_gets_tools_later() {
    let dir = tempdir::Dir::new();
    let [sets, empty] = &places(dir.path(), [SETS, EMPTY]).await;
    let project = sets.host.project(&sets.repo).await.unwrap();
    let thread = hiring_thread(&project).await;
    let there = moved(sets, empty, thread.id()).await.unwrap();
    finished(&sets.host).await;
    let own = empty.started_in_t3().await;
    let text = "---\nname: draw\ndescription: Draws.\n---\n".to_owned();
    let files = [("SKILL.md".to_owned(), text)];
    let blocks = Blocks {
        mcp_servers: alpha_and_beta().into(),
        skills: [("draw".to_owned(), files.into())].into(),
        ..Default::default()
    };
    gives_all(&empty.host, blocks).await;
    let arrived = empty.open(&there).await;
    let switched = async || arrived.record().await.unwrap()["thread"]["toolOverrides"].clone();
    settle("the limits hold", async || {
        let off = json!({"mcpServers": {"alpha": false, "beta": false}, "skills": {"draw": false}});
        (switched().await == off).then_some(())
    })
    .await;
    assert_eq!(empty.on(&there).await, [""; 0]);
    assert_eq!(empty.on(&own).await, ["alpha", "beta"]);
    tell(&arrived, "offered").await;
    let offered = |s: &Snapshot| {
        let mut texts = s.transcript.iter().map(|item| item.text.clone());
        texts.find(|text| text.starts_with("offered: "))
    };
    let said = offered(&wait(&arrived, |s| offered(s).is_some()).await).unwrap();
    assert_eq!(said, "offered: ");
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).unwrap()
    }

    fn other(&mut self, than: usize) -> usize {
        (than + 1 + self.roll(2)) % 3
    }
}

#[derive(Debug, Clone, Copy)]
enum Begun {
    HiringBot,
    HiringThread,
    ThreadOfT3,
    Bot,
}

struct Moves {
    places: [Place; 3],
    at: usize,
    thread: String,
    copies: Vec<(usize, String)>,
    deleted: Vec<String>,
    agent: bool,
    apart: Option<usize>,
    allowed: Option<&'static [&'static str]>,
    tooled: bool,
}

impl Moves {
    async fn begin(dir: &Path, begun: Begun) -> Self {
        let places = three(dir).await;
        let at = if matches!(begun, Begun::Bot) {
            OPEN
        } else {
            SETS
        };
        let place = &places[at];
        let thread = match begun {
            Begun::HiringBot | Begun::Bot => {
                let bot = match at {
                    SETS => hiring_bot(&place.repo),
                    _ => news_bot(&place.repo),
                };
                let created = place.host.agent_create(bot).await.unwrap();
                std::fs::write(created.memory.join("notes.md"), "x".repeat(LARGE)).unwrap();
                created.thread
            }
            Begun::HiringThread => {
                let project = place.host.project(&place.repo).await.unwrap();
                hiring_thread(&project).await.id().to_owned()
            }
            Begun::ThreadOfT3 => place.started_in_t3().await,
        };
        Self {
            places,
            at,
            thread,
            copies: Vec::new(),
            deleted: Vec::new(),
            agent: matches!(begun, Begun::HiringBot | Begun::Bot),
            apart: None,
            allowed: match begun {
                Begun::HiringBot | Begun::HiringThread => Some(&["beta"]),
                Begun::ThreadOfT3 => Some(&[]),
                Begun::Bot => None,
            },
            tooled: false,
        }
    }

    fn gives_all(&self, at: usize) -> bool {
        at == OPEN || at == EMPTY && self.tooled
    }

    async fn wrong(&self) -> Option<String> {
        let (mut agents, mut left) = (Vec::new(), Vec::new());
        for (at, place) in self.places.iter().enumerate() {
            let here = place.host.agents().await.unwrap().into_iter();
            agents.extend(here.map(|agent| (at, agent.thread)));
            left.extend(place.unfinished().await.into_iter().map(|one| (at, one)));
        }
        let seen = format!("agents {agents:?}, unfinished {left:?}");
        if left
            .iter()
            .any(|(_, one)| one.agent.is_none() && !one.limited)
        {
            return Some(format!("nothing is left to move: {seen}"));
        }
        let told: Vec<_> = left.iter().filter(|(_, one)| one.agent.is_some()).collect();
        let whole = match (&agents[..], &told[..]) {
            ([], []) => !self.agent,
            ([(at, thread)], []) => {
                let along = *at == self.at && *thread == self.thread;
                let copy = self.copies.iter().any(|(_, copy)| copy == thread);
                let goes_on = self.apart == Some(*at) && !copy && !self.deleted.contains(thread);
                self.agent && (along || goes_on)
            }
            ([(at, thread)], [(from, one)]) => {
                self.agent && at == from && *thread == one.thread && *thread != self.thread
            }
            _ => false,
        };
        if !whole {
            return Some(format!("the agent is not in one place: {seen}"));
        }
        let tools = self.places[self.at].on(&self.thread).await;
        let allowed = self.allowed.unwrap_or(&["alpha", "beta"]);
        let more = tools.iter().any(|name| !allowed.contains(&name.as_str()));
        if more && !left.iter().any(|(_, one)| one.limited) {
            return Some(format!("{tools:?} is more than its limits: {seen}"));
        }
        None
    }

    async fn holds(&self, step: &str) {
        let mut last = String::new();
        let looked = tokio::time::timeout(Duration::from_secs(60), async {
            while let Some(wrong) = self.wrong().await {
                last = wrong;
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
        if looked.await.is_err() {
            panic!("after {step}: {last}");
        }
    }

    async fn restart(&mut self, at: usize) {
        self.places[at].restart().await;
        for other in (0..3).filter(|other| *other != at) {
            self.places[other].told_where_t3_is(&self.places[at]);
        }
    }

    async fn rests(&self) {
        let busy = |status| matches!(status, TurnStatus::Queued | TurnStatus::Running);
        let thread = self.places[self.at].open(&self.thread).await;
        wait(&thread, |s| !s.turns.iter().any(|t| busy(t.status))).await;
    }

    fn goes(&mut self, to: usize, thread: String) {
        let left = std::mem::replace(&mut self.thread, thread);
        self.copies
            .push((std::mem::replace(&mut self.at, to), left));
    }

    async fn step(&mut self, dice: &mut Dice) -> String {
        let (at, to) = (self.at, dice.other(self.at));
        let way = format!("{} to {}", NAMES[at], NAMES[to]);
        match dice.roll(16) {
            0..=2 => {
                self.rests().await;
                let went = moved(&self.places[at], &self.places[to], &self.thread).await;
                assert!(
                    at != SETS || !self.gives_all(to) || went.is_err(),
                    "limits do not hold there"
                );
                match went {
                    Ok(thread) => {
                        self.goes(to, thread);
                        format!("a move from {way}")
                    }
                    Err(why) => format!("a refused move from {way}: {why}"),
                }
            }
            3..=5 => {
                self.rests().await;
                let thread = moved_by_t3(&self.places[at], &self.places[to], &self.thread).await;
                self.goes(to, thread);
                format!("a move by T3 from {way}")
            }
            6 => self.lose_the_answer(to, dice).await,
            12 => self.end_t3_during_an_adoption(to).await,
            13 | 14 => self.delete_a_copy(dice).await,
            15 => self.empty_gets_tools(dice).await,
            7 => {
                let refuse = dice.roll(2) == 0;
                self.places[to].refuse_agents(refuse);
                format!("{} refuses agents: {refuse}", NAMES[to])
            }
            8 => {
                let from = dice.roll(3);
                let to = dice.other(from);
                let cut = dice.roll(2) == 0;
                let (from_, to_) = (&self.places[from], &self.places[to]);
                from_.reach(to_, if cut { NOWHERE } else { &to_.url });
                format!("{} is cut from {}: {cut}", NAMES[from], NAMES[to])
            }
            9 => {
                self.restart(to).await;
                format!("a restart of {}", NAMES[to])
            }
            10 if self.agent && dice.roll(3) == 0 => {
                let mut removed = false;
                for place in &self.places {
                    removed |= place.host.agent_remove("news-bot").await.is_ok();
                }
                self.agent = !removed;
                format!("the agent is removed: {removed}")
            }
            _ => {
                for place in &self.places {
                    for one in place.unfinished().await {
                        let _ = place.host.finish_move(&one.thread).await;
                    }
                }
                "another try".to_owned()
            }
        }
    }

    async fn empty_gets_tools(&mut self, dice: &mut Dice) -> String {
        let from = NAMES[self.at];
        let arrives = !self.tooled && self.at != EMPTY && dice.roll(3) > 0;
        if arrives {
            self.rests().await;
            let (here, empty) = (&self.places[self.at], &self.places[EMPTY]);
            let thread = moved_by_t3(here, empty, &self.thread).await;
            self.goes(EMPTY, thread);
            self.holds("a move by T3 to empty").await;
        }
        without_sets(&self.places[EMPTY].host).await;
        self.tooled = true;
        match arrives {
            true => format!("empty gets tools after a move by T3 from {from}"),
            false => "empty gets tools".to_owned(),
        }
    }

    async fn delete_a_copy(&mut self, dice: &mut Dice) -> String {
        if self.copies.is_empty() {
            return "no copy to delete".to_owned();
        }
        let newest = self.copies.len() - 1;
        let chosen = if dice.roll(3) == 0 {
            dice.roll(newest + 1)
        } else {
            newest
        };
        let (at, copy) = self.copies.remove(chosen);
        let agents = self.places[at].host.agents().await.unwrap();
        if agents.iter().any(|agent| agent.thread == copy) {
            self.apart = Some(at);
        }
        self.places[at].delete(&copy).await;
        self.deleted.push(copy);
        format!("the copy on {} is deleted", NAMES[at])
    }

    async fn leaves_with_its_agent(&self, to: usize) -> bool {
        let here = self.places[self.at].host.agents().await.unwrap();
        let sent = here.iter().any(|agent| agent.thread == self.thread);
        if sent && !self.gives_all(to) {
            self.rests().await;
            self.places[to].refuse_agents(false);
            let (from, there) = (&self.places[self.at], &self.places[to]);
            from.reach(there, &there.url);
            return true;
        }
        false
    }

    async fn end_t3_during_an_adoption(&mut self, to: usize) -> String {
        if !self.leaves_with_its_agent(to).await {
            return "no adoption to end T3 in".to_owned();
        }
        let ends = end_t3_while_an_agent_arrives(&self.places[to].home);
        let from = &self.places[self.at];
        let thread = moved_by_t3(from, &self.places[to], &self.thread).await;
        ends.await.unwrap();
        self.goes(to, thread);
        self.restart(to).await;
        format!("T3 of {} ends while the agent arrives", NAMES[to])
    }

    async fn lose_the_answer(&mut self, to: usize, dice: &mut Dice) -> String {
        let at = self.at;
        if !self.leaves_with_its_agent(to).await {
            return "no answer to lose".to_owned();
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let lossy = format!("ws://{}", listener.local_addr().unwrap());
        let (from, there) = (&self.places[at], &self.places[to]);
        from.reach(there, &lossy);
        let lost = answer_lost(listener, there.url.clone(), &there.host, true);
        let (thread, ()) = tokio::join!(moved_by_t3(from, there, &self.thread), lost);
        let restart = dice.roll(2) == 0;
        if restart {
            self.restart(at).await;
        }
        let (from, there) = (&self.places[at], &self.places[to]);
        from.reach(there, &there.url);
        self.goes(to, thread);
        format!("a lost answer from {}, restart {restart}", NAMES[to])
    }

    async fn heal(&mut self) {
        for from in 0..3 {
            for to in (0..3).filter(|to| *to != from) {
                self.places[from].reach(&self.places[to], &self.places[to].url);
            }
            self.places[from].refuse_agents(false);
            apply_sets(&self.places[from].host, "w1", both_sets()).await;
        }
        for at in 0..3 {
            self.restart(at).await;
        }
        settle("everything arrived", async || {
            let mut left = 0;
            for place in &self.places {
                let unfinished = place.unfinished().await.into_iter();
                for one in unfinished.filter(|one| !self.deleted.contains(&one.arrived_as)) {
                    left += 1;
                    if !one.trying {
                        let _ = place.host.finish_move(&one.thread).await;
                    }
                }
            }
            (left == 0).then_some(())
        })
        .await;
    }
}

async fn any_moves(seed: u64, steps: usize) {
    let dir = tempdir::Dir::new();
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let begun = [
        Begun::HiringBot,
        Begun::HiringThread,
        Begun::ThreadOfT3,
        Begun::Bot,
    ][dice.roll(4)];
    println!("seed {seed}: {begun:?}");
    let mut moves = Moves::begin(dir.path(), begun).await;
    moves.holds("the start").await;
    for number in 1..=steps {
        let step = moves.step(&mut dice).await;
        println!("{number}: {step}");
        moves.holds(&step).await;
    }
    moves.heal().await;
    moves.holds("the repair").await;
}

fn from_env(name: &str, otherwise: u64) -> u64 {
    let given = std::env::var(name).ok();
    given.map_or(otherwise, |given| given.parse().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn any_order_of_moves_keeps_one_agent_and_the_limits_or_says_what_is_left() {
    let steps = usize::try_from(from_env("MOVES_STEPS", 8)).unwrap();
    any_moves(from_env("MOVES_SEED", 7), steps).await;
}

async fn transferring_agent(first: &Place, middle: &Place) -> Agent {
    apply_sets(&middle.host, "w1", both_sets()).await;
    let agent = first
        .host
        .agent_create(news_bot(&first.repo))
        .await
        .unwrap();
    wait(&first.open(&agent.thread).await, completed(1)).await;
    first
        .host
        .agent_routine_add("news-bot", every_hour("Inherited", "Read."))
        .await
        .unwrap();
    agent
}

async fn wait_for_arrival_tools(thread: &remote::Thread) {
    wait(thread, |s| {
        !s.turns
            .iter()
            .any(|turn| matches!(turn.status, TurnStatus::Queued | TurnStatus::Running))
    })
    .await;
    on_set(thread, ThreadSet::None, &[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_move_from_liquid_takes_along_what_still_waits_for_a_person() {
    let dir = tempdir::Dir::new();
    let [last, middle, first] = &three(dir.path()).await;
    let agent = transferring_agent(first, middle).await;
    let chosen = first
        .host
        .agent_routine_add("news-bot", every_hour("Chosen", "Read."));
    chosen.await.unwrap();
    let there = moved(first, middle, &agent.thread).await.unwrap();
    handoff::left(&first.host).await;
    are(&middle.host, &[("Chosen", false), ("Inherited", false)]).await;
    let thread = middle.open(&there).await;
    wait_for_arrival_tools(&thread).await;
    let task = in_t3(&middle.home, "Chosen").await.unwrap();
    let (id, made) = (
        task["id"].as_str().unwrap(),
        task["createdAt"].as_str().unwrap(),
    );
    let on = middle.host.change_task(id, made, TaskChange::Enabled(true));
    on.await.unwrap();
    let liquid = middle.host.clone().for_liquid();
    liquid
        .agent_routine_add(
            "news-bot",
            NewRoutine {
                id: Some("own".into()),
                ..every_hour("Owned", "Read.")
            },
        )
        .await
        .unwrap();
    wait(&thread, |s| {
        s.turns
            .last()
            .is_some_and(|turn| turn.status == TurnStatus::Completed)
    })
    .await;
    last.refuse_agents(true);
    let project = liquid.project(&middle.repo).await.unwrap();
    let leaving = project.open(&there).await.unwrap();
    let started = leaving.handoff_start(&last.environment, None, None).await;
    started.unwrap();
    gone(&leaving).await;
    assert!(
        unfinished(&middle.host, &there)
            .await
            .reason
            .contains("refused")
    );
    last.refuse_agents(false);
    liquid.finish_move(&there).await.unwrap();
    handoff::left(&middle.host).await;
    are(&last.host, &[("Inherited", false), ("Owned", false)]).await;
    assert_eq!(starting(&last.host).await.len(), 2);
    let mut left: Vec<_> = t3_tasks(&middle.home).await;
    left.sort_by_key(|task| task["title"].to_string());
    let left: Vec<_> = left
        .iter()
        .map(|task| (&task["title"], &task["enabled"]))
        .collect();
    assert_eq!(
        left,
        [
            (&json!("Chosen"), &json!(true)),
            (&json!("Inherited"), &json!(false)),
            (&json!("Owned"), &json!(false))
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_from_liquid_before_the_profile_arrived_forwards_its_routines_switched_off() {
    let dir = tempdir::Dir::new();
    let [last, middle, first] = &three(dir.path()).await;
    let agent = transferring_agent(first, middle).await;
    middle.refuse_agents(true);
    let there = moved(first, middle, &agent.thread).await.unwrap();
    unfinished(&first.host, &agent.thread).await;
    let liquid = middle.host.clone().for_liquid();
    let thread = liquid
        .project(&middle.repo)
        .await
        .unwrap()
        .open(&there)
        .await
        .unwrap();
    wait_for_arrival_tools(&thread).await;
    thread
        .handoff_start(&last.environment, None, None)
        .await
        .unwrap();
    wait(&thread, |s| departed(s).is_some()).await;
    middle.refuse_agents(false);
    first.host.finish_move(&agent.thread).await.unwrap();
    settle("the late profile arrives", async || {
        last.host.agents().await.ok()?.into_iter().next()
    })
    .await;
    handoff::left(&middle.host).await;
    are(&last.host, &[("Inherited", false)]).await;
    assert_eq!(starting(&last.host).await.len(), 1);
    assert_eq!(t3_tasks(&middle.home).await[0]["enabled"], false);
}
