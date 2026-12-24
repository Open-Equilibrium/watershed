use super::handoff::{
    LARGE, answer_lost, depart, depart_by_t3, departed, departing_bot, destination_at, finished,
    hiring_thread, moved_once, point_at, store, tried, unfinished, without_sets,
};
use super::*;
use meta_harness_core::UnfinishedMove;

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
        let (service, host) = start_service(&self.home).await;
        (self.service, self.host) = (Some(service), host);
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
}

async fn three(dir: &Path) -> [Place; 3] {
    let (origin, url) = shared_remote(dir);
    let repos = NAMES.map(|name| clone_project(dir, &origin, &url, &format!("repo-{name}")));
    let [one, two, three] = repos;
    let (one, two, three) = tokio::join!(
        Place::new(dir, NAMES[0], one),
        Place::new(dir, NAMES[1], two),
        Place::new(dir, NAMES[2], three),
    );
    let places = [one, two, three];
    for from in 0..3 {
        for to in (0..3).filter(|to| *to != from) {
            let code = invite(&places[to].host, ClientKind::Host, Access::FullAccess).await;
            let access = Some(Access::FullAccess);
            let linking = places[from].host.host_add(&places[to].url, &code, access);
            linking.await.unwrap();
            let names = "UPDATE host_link SET name = ?1 WHERE environment = ?2";
            let named = [NAMES[to], &places[to].environment];
            places[from].store().execute(names, named).unwrap();
        }
    }
    apply_sets(&places[SETS].host, "w1", both_sets()).await;
    without_sets(&places[OPEN].host).await;
    places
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

struct Moves {
    places: [Place; 3],
    at: usize,
    thread: String,
    agent: bool,
    limited: bool,
    healed: bool,
}

impl Moves {
    async fn begin(dir: &Path, agent: bool, limited: bool) -> Self {
        let places = three(dir).await;
        let at = if limited { SETS } else { OPEN };
        let place = &places[at];
        let thread = match (agent, limited) {
            (true, _) => {
                let bot = match limited {
                    true => hiring_bot(&place.repo),
                    false => news_bot(&place.repo),
                };
                let created = place.host.agent_create(bot).await.unwrap();
                std::fs::write(created.memory.join("notes.md"), "x".repeat(LARGE)).unwrap();
                created.thread
            }
            (false, true) => {
                let project = place.host.project(&place.repo).await.unwrap();
                hiring_thread(&project).await.id().to_owned()
            }
            (false, false) => {
                let project = place.host.project(&place.repo).await.unwrap();
                let begun = start("Go", worktree(), Permissions::FullAccess);
                project.start(begun).await.unwrap().id().to_owned()
            }
        };
        Self {
            places,
            at,
            thread,
            agent,
            limited,
            healed: false,
        }
    }

    async fn tools(&self) -> Vec<String> {
        let place = &self.places[self.at];
        match self.at {
            OPEN if !self.healed => vec!["alpha".to_owned(), "beta".to_owned()],
            EMPTY if !self.healed => Vec::new(),
            _ => {
                let on = overrides(&place.open(&self.thread).await).await;
                let on = on.as_object().unwrap().iter();
                on.filter(|(_, on)| **on == true)
                    .map(|(name, _)| name.clone())
                    .collect()
            }
        }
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
            ([(at, thread)], []) => self.agent && *at == self.at && *thread == self.thread,
            ([(at, thread)], [(from, one)]) => {
                self.agent && at == from && *thread == one.thread && *thread != self.thread
            }
            _ => false,
        };
        if !whole {
            return Some(format!("the agent is not in one place: {seen}"));
        }
        let tools = self.tools().await;
        let more = self.limited && tools.iter().any(|name| name != "beta");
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
        (self.at, self.thread) = (to, thread);
    }

    async fn step(&mut self, dice: &mut Dice) -> String {
        let (at, to) = (self.at, dice.other(self.at));
        let way = format!("{} to {}", NAMES[at], NAMES[to]);
        match dice.roll(12) {
            0..=2 => {
                self.rests().await;
                let went = moved(&self.places[at], &self.places[to], &self.thread).await;
                assert!(
                    (at, to) != (SETS, OPEN) || went.is_err(),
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

    async fn lose_the_answer(&mut self, to: usize, dice: &mut Dice) -> String {
        let at = self.at;
        let here = self.places[at].host.agents().await.unwrap();
        let sent = here.iter().any(|agent| agent.thread == self.thread);
        if !sent || to == OPEN {
            return "no answer to lose".to_owned();
        }
        self.rests().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let lossy = format!("ws://{}", listener.local_addr().unwrap());
        self.places[to].refuse_agents(false);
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
        self.healed = true;
        for at in 0..3 {
            self.restart(at).await;
        }
        settle("everything arrived", async || {
            let mut left = 0;
            for place in &self.places {
                for one in place.unfinished().await {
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
    let (agent, limited) = [(true, true), (false, true), (true, false)][dice.roll(3)];
    println!("seed {seed}: agent {agent}, limited {limited}");
    let mut moves = Moves::begin(dir.path(), agent, limited).await;
    moves.holds("the start").await;
    for number in 1..=steps {
        let step = moves.step(&mut dice).await;
        println!("{number}: {step}");
        moves.holds(&step).await;
    }
    moves.heal().await;
    moves.holds("the repair").await;
    let agents = moves.places[moves.at].host.agents().await.unwrap();
    let there: Vec<_> = agents.iter().map(|agent| &agent.thread).collect();
    assert_eq!(
        there,
        moves
            .agent
            .then_some(&moves.thread)
            .into_iter()
            .collect::<Vec<_>>()
    );
}

fn from_env(name: &str, otherwise: u64) -> u64 {
    let given = std::env::var(name).ok();
    given.map_or(otherwise, |given| given.parse().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn any_order_of_moves_keeps_one_agent_and_the_limits_or_says_what_is_left() {
    let steps = usize::try_from(from_env("MOVES_STEPS", 8)).unwrap();
    any_moves(from_env("MOVES_SEED", 2), steps).await;
}
