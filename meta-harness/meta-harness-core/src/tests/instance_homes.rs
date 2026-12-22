use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::capabilities::approve;
use super::config::{Fixture, instruction, propose, skill};
use super::fake_t3::{Fake, fail, ok};
use super::{put, read};
use crate::config::{ApplyReport, BlockState, Blocks, Follows, Homes, Person, sign_out_codex};
use crate::service::config::Tools;
use crate::t3::Client;

const LOGIN: &str = "CLAUDE_SECURESTORAGE_CONFIG_DIR";

struct Host {
    fixture: Fixture,
    settings: Arc<Mutex<Value>>,
    refuses: Arc<AtomicBool>,
    fake: Fake,
    client: Client,
    homes: Homes,
    tools: Tools,
}

impl Host {
    async fn new(instances: impl Fn(&Accounts) -> Value) -> Self {
        let fixture = Fixture::new();
        let base = Accounts(fixture.dir().to_path_buf());
        let settings = json!({"mcpServers": {}, "disabledSkills": [],
            "providerInstances": instances(&base)});
        let settings = Arc::new(Mutex::new(settings));
        let refuses = Arc::new(AtomicBool::new(false));
        let (held, refusing) = (settings.clone(), refuses.clone());
        let fake = Fake::start(move |tag, payload, id| {
            let mut held = held.lock().unwrap();
            if tag == "server.getConfig" {
                return vec![ok(id, json!({"settings": *held}))];
            }
            let mutation = &payload["providerInstanceMutation"];
            if refusing.load(Ordering::SeqCst) && mutation.is_object() {
                let error = json!({"_tag": "Fail", "error": {"message": "Cannot save"}});
                return vec![fail(id, error)];
            }
            if let Some(instance) = mutation["instanceId"].as_str() {
                held["providerInstances"][instance] = mutation["instance"].clone();
            }
            vec![ok(id, json!({}))]
        })
        .await;
        let person = Person {
            folder: base.0.clone(),
            codex: base.own(".codex"),
            claude: None,
        };
        Self {
            homes: Homes::under(&base.0.join("meta")),
            tools: Tools::default().for_person(Arc::new(person)),
            client: fake.client().await,
            fixture,
            settings,
            refuses,
            fake,
        }
    }

    fn own(&self, name: &str) -> PathBuf {
        self.fixture.dir().join(name)
    }

    fn managed(&self, name: &str) -> PathBuf {
        self.fixture.dir().join("meta/harness/instances").join(name)
    }

    fn entry(&self, instance: &str) -> Value {
        self.settings.lock().unwrap()["providerInstances"][instance].clone()
    }

    fn drop_entry(&self, instance: &str) {
        let mut settings = self.settings.lock().unwrap();
        let instances = settings["providerInstances"].as_object_mut().unwrap();
        instances.remove(instance).unwrap();
    }

    async fn push(&self) -> Option<String> {
        let store = &self.fixture.store;
        let outcome = self.tools.push(store, &self.homes, &self.client).await;
        assert_eq!(outcome.failure, None);
        outcome.homes
    }

    fn take(&self, blocks: &Blocks) -> ApplyReport {
        let north = Follows {
            workspace: "w1".to_owned(),
            name: "North".to_owned(),
        };
        let write = |blocks: &Blocks| self.homes.write(blocks, &self.own(".codex"));
        let store = &self.fixture.store;
        store
            .apply(&north, blocks, None, [&[], &[]], write)
            .unwrap()
    }
}

struct Accounts(PathBuf);

impl Accounts {
    fn own(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

fn blocks(text: &str) -> Blocks {
    let mut blocks = Blocks::default();
    crate::config::apply(&mut blocks, instruction("rules", text));
    crate::config::apply(&mut blocks, skill("review"));
    blocks
}

fn states(report: &ApplyReport) -> Vec<BlockState> {
    let blocks = report.blocks.iter();
    blocks.map(|entry| entry.state.clone()).collect()
}

fn holds(home: &Path, file: &str, text: &str) {
    assert_eq!(read(&home.join(file)), format!("{text}\n"));
    assert!(home.join("skills/review/SKILL.md").is_file());
}

fn accounts(base: &Accounts) -> Value {
    for (file, text) in [
        ("a/AGENTS.md", "a's own rules"),
        ("a/config.toml", "model = \"own\""),
        ("a/auth.json", "login a"),
        ("a/sessions/2026/thread.jsonl", "said before"),
        ("b/auth.json", "login b"),
        ("c/CLAUDE.md", "c's own rules"),
        ("c/projects/repo/thread.jsonl", "said before"),
    ] {
        put(base.own(file), text);
    }
    json!({
        "codex": {"driver": "codex"},
        "work": {"driver": "codex", "displayName": "Work", "config": {"homePath": "~/a/",
            "customModels": ["own"]}},
        "Work": {"driver": "codex", "config":
            {"homePath": base.own("a"), "shadowHomePath": base.own("b")}},
        "mine": {"driver": "claudeAgent", "enabled": false,
            "environment": [{"name": "KEY", "value": "v", "sensitive": false}],
            "config": {"homePath": base.own("c")}},
        "plain": {"driver": "claudeAgent"},
        "other": {"driver": "pi", "config": {"homePath": base.own("d")}},
    })
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn every_added_account_takes_the_blocks_and_keeps_its_own_login_and_threads() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);

    let (work, second) = (host.managed("codex-work"), host.managed("codex-+work"));
    let (mine, plain) = (host.managed("claude-mine"), host.managed("claude-plain"));
    for (home, file) in [
        (&work, "AGENTS.md"),
        (&second, "AGENTS.md"),
        (&mine, "CLAUDE.md"),
        (&plain, "CLAUDE.md"),
    ] {
        holds(home, file, "Test first.");
    }
    assert_eq!(read(&work.join("auth.json")), "login a");
    assert_eq!(read(&second.join("auth.json")), "login b");
    for home in [&work, &second] {
        assert_eq!(
            read(&home.join("sessions/2026/thread.jsonl")),
            "said before"
        );
        assert!(!home.join("config.toml").exists());
    }
    let thread = mine.join("projects/repo/thread.jsonl");
    assert_eq!(read(&thread), "said before");
    assert_eq!(read(&host.own("a/AGENTS.md")), "a's own rules");
    assert_eq!(read(&host.own("c/CLAUDE.md")), "c's own rules");
    let kept: Value = serde_json::from_str(&read(&mine.join("settings.json"))).unwrap();
    assert!(kept["cleanupPeriodDays"].as_u64().unwrap() > 3650);

    assert_eq!(
        host.entry("work"),
        json!({"driver": "codex", "displayName": "Work",
            "config": {"homePath": work, "customModels": ["own"]}})
    );
    assert_eq!(
        host.entry("Work"),
        json!({"driver": "codex", "config": {"homePath": second}})
    );
    let login = |dir: Value| json!({"name": LOGIN, "value": dir, "sensitive": false});
    assert_eq!(
        host.entry("mine"),
        json!({"driver": "claudeAgent", "enabled": false, "config": {"homePath": mine},
            "environment": [{"name": "KEY", "value": "v", "sensitive": false},
                login(json!(host.own("c")))]})
    );
    assert_eq!(
        host.entry("plain")["environment"],
        json!([login(json!(""))])
    );
    assert_eq!(host.entry("codex"), json!({"driver": "codex"}));
    assert_eq!(
        host.entry("other")["config"]["homePath"],
        json!(host.own("d"))
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_later_change_reaches_every_account_and_moves_none_again() {
    let host = Host::new(accounts).await;
    host.push().await;
    let moved = host.fake.payloads("server.updateSettings").len();
    let reopened = Homes::under(&host.own("meta"));
    reopened.load(&host.fixture.store).unwrap();
    for (homes, text) in [(&host.homes, "First."), (&reopened, "Second.")] {
        let write = |blocks: &Blocks| homes.write(blocks, &host.own(".codex"));
        let store = &host.fixture.store;
        let number = propose(store, vec![instruction("rules", text)]);
        store.approve("cli", number, write).unwrap();
        host.push().await;
        for file in [
            "codex-work/AGENTS.md",
            "codex-+work/AGENTS.md",
            "claude-mine/CLAUDE.md",
            "claude-plain/CLAUDE.md",
        ] {
            assert_eq!(read(&host.managed(file)), format!("{text}\n"));
        }
        assert_eq!(read(&host.managed("codex-+work/auth.json")), "login b");
    }
    assert_eq!(host.fake.payloads("server.updateSettings").len(), moved);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_tells_once_what_no_longer_applies_from_its_own_folder() {
    let host = Host::new(accounts).await;
    put(host.own("a/skills/.system/imagegen/SKILL.md"), "built in");
    put(host.own("c/skills/ship/SKILL.md"), "own skill");
    put(host.own("c/settings.json"), "");
    host.push().await;
    let store = &host.fixture.store;
    let unused = |homes: &Homes, instance: &str| {
        let unused = homes.unused(instance)?;
        Some((PathBuf::from(unused.folder), unused.holds.join(" ")))
    };
    let homes = &host.homes;
    let own = |name: &str, holds: &str| Some((host.own(name), holds.to_owned()));
    assert_eq!(unused(homes, "work"), own("a", "AGENTS.md config.toml"));
    assert_eq!(unused(homes, "mine"), own("c", "CLAUDE.md skills"));
    assert_eq!(unused(homes, "plain"), None);
    assert_eq!(unused(homes, "codex"), None);

    homes.told(store, "work").unwrap();
    assert!(homes.told(store, "codex").is_err());
    host.push().await;
    let reopened = Homes::under(&host.own("meta"));
    reopened.load(store).unwrap();
    for homes in [homes, &reopened] {
        assert_eq!(unused(homes, "work"), None);
        assert_eq!(unused(homes, "Work"), own("a", "AGENTS.md config.toml"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_count_as_applied_once_every_account_has_them() {
    let host = Host::new(|base| {
        json!({"good": {"driver": "codex", "config": {"homePath": base.own("a")}},
            "stuck": {"driver": "codex", "config": {"homePath": base.own("b")}}})
    })
    .await;
    put(host.managed("codex-stuck").join("AGENTS.md/in the way"), "");
    let report = host.take(&blocks("Test first."));
    let applied = vec![BlockState::Applied; 2];
    assert_eq!(states(&report), applied);
    let error = host.push().await.expect("a home is missing");
    assert!(error.contains("codex-stuck"), "{error}");
    holds(&host.managed("codex-good"), "AGENTS.md", "Test first.");
    assert_eq!(
        host.entry("stuck")["config"]["homePath"],
        json!(host.own("b"))
    );
    for state in states(&host.tools.outcome().mark(report.clone(), false)) {
        assert!(matches!(state, BlockState::Failed(reason) if reason == error));
    }

    std::fs::remove_dir_all(host.managed("codex-stuck")).unwrap();
    host.refuses.store(true, Ordering::SeqCst);
    assert!(host.push().await.is_some());
    host.refuses.store(false, Ordering::SeqCst);
    assert_eq!(host.push().await, None);
    holds(&host.managed("codex-stuck"), "AGENTS.md", "Test first.");
    let marked = host.tools.outcome().mark(report, false);
    assert_eq!(states(&marked), applied);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_own_folder_holds_up_only_the_account_it_belongs_to() {
    let host = Host::new(|base| {
        json!({"good": {"driver": "claudeAgent", "config": {"homePath": base.own("a")}},
            "gone": {"driver": "claudeAgent", "config": {"homePath": base.own("disk/b")}}})
    })
    .await;
    assert_eq!(host.push().await, None);
    std::fs::remove_dir_all(host.own("disk")).unwrap();
    put(host.own("disk"), "not a folder");
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);
    for home in ["claude-good", "claude-gone"] {
        holds(&host.managed(home), "CLAUDE.md", "Test first.");
    }

    host.settings.lock().unwrap()["providerInstances"]["late"] =
        json!({"driver": "claudeAgent", "config": {"homePath": host.own("disk/c")}});
    let error = host.push().await.expect("the folder cannot be linked");
    assert!(error.contains("disk"), "{error}");
    assert_eq!(
        host.entry("late")["config"]["homePath"],
        json!(host.own("disk/c"))
    );
    host.take(&blocks("Later."));
    holds(&host.managed("claude-good"), "CLAUDE.md", "Later.");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_account_leaves_no_home_and_every_login_and_own_file() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    host.push().await;
    host.drop_entry("work");
    host.drop_entry("mine");
    assert_eq!(host.push().await, None);
    assert!(!host.managed("codex-work").exists() && !host.managed("claude-mine").exists());
    for (file, text) in [
        ("a/auth.json", "login a"),
        ("a/AGENTS.md", "a's own rules"),
        ("a/sessions/2026/thread.jsonl", "said before"),
        ("c/projects/repo/thread.jsonl", "said before"),
    ] {
        assert_eq!(read(&host.own(file)), text);
    }
    let second = host.managed("codex-+work");
    holds(&second, "AGENTS.md", "Test first.");
    assert_eq!(read(&second.join("auth.json")), "login b");

    host.take(&blocks("Later."));
    assert!(!host.managed("codex-work").exists());
    holds(&second, "AGENTS.md", "Later.");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_account_is_ready_before_t3_starts_it() {
    let host = Host::new(|_| json!({})).await;
    approve(
        &host.fixture.store,
        vec![instruction("rules", "Test first.")],
    );
    let mut entry = json!({"driver": "codex", "enabled": true, "config": {
        "homePath": "~/new", "setupMode": "existing"}});
    let store = &host.fixture.store;
    host.homes
        .prepare(store, host.tools.person(), "fresh", &mut entry)
        .unwrap();
    let home = host.managed("codex-fresh");
    assert_eq!(
        entry,
        json!({"driver": "codex", "enabled": true, "config": {"homePath": home,
            "setupMode": "existing"}})
    );
    assert_eq!(read(&home.join("AGENTS.md")), "Test first.\n");
    std::fs::write(home.join("auth.json"), "signed in").unwrap();
    assert_eq!(read(&host.own("new/auth.json")), "signed in");
    let mut other = json!({"driver": "pi"});
    host.homes
        .prepare(store, host.tools.person(), "pi_second", &mut other)
        .unwrap();
    assert_eq!(other, json!({"driver": "pi"}));

    assert_eq!(host.push().await, None);
    assert!(!home.exists(), "T3 never took the instance");
    assert_eq!(read(&host.own("new/auth.json")), "signed in");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_out_ends_only_the_login_of_its_account() {
    let host = Host::new(accounts).await;
    host.push().await;
    let person = host.own(".codex");
    put(person.join("auth.json"), "the person's login");
    let homes = &host.homes;
    assert_eq!(homes.codex_login("mine", &person), None);
    let (home, login) = homes.codex_login("Work", &person).unwrap();
    assert_eq!(
        (&home, &login),
        (&host.managed("codex-+work"), &host.own("b"))
    );
    let linked = home.join("auth.json");
    let done = async {
        std::fs::remove_file(&linked).unwrap();
        Ok(())
    };
    sign_out_codex(&home, &login, done).await.unwrap();
    assert!(!host.own("b/auth.json").exists());
    assert_eq!(read(&host.own("a/auth.json")), "login a");
    assert_eq!(read(&person.join("auth.json")), "the person's login");
    std::fs::write(&linked, "next login").unwrap();
    assert_eq!(read(&host.own("b/auth.json")), "next login");
    let elsewhere = |instance: &str| homes.own_login(instance, host.tools.person());
    assert_eq!(elsewhere("work"), Some(true));
    assert_eq!(elsewhere("plain"), Some(false));
    assert_eq!(elsewhere("codex"), None);

    let shared = host.own("a/auth.json");
    let (home, login) = homes.codex_login("work", &person).unwrap();
    let linked = home.join("auth.json");
    std::fs::remove_file(&linked).unwrap();
    std::fs::hard_link(&shared, &linked).unwrap();
    let done = async {
        std::fs::remove_file(&linked).unwrap();
        Ok(())
    };
    sign_out_codex(&home, &login, done).await.unwrap();
    assert!(!shared.exists(), "a hard link shares the login as well");
    std::fs::write(&shared, "next login").unwrap();
    assert_eq!(read(&linked), "next login");
}
