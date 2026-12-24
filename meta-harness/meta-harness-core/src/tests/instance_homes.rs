use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt as _;
use serde_json::{Value, json};

use super::capabilities::approve;
use super::config::{Fixture, instruction, propose, skill};
use super::fake_t3::{Fake, chunk, fail, ok};
use super::{put, read, until};
use crate::config::{ApplyReport, BlockState, Blocks, Follows, Homes, Person, sign_out_codex};
use crate::service::config::Tools;
use crate::t3::{Client, SHELL};

const LOGIN: &str = "CLAUDE_SECURESTORAGE_CONFIG_DIR";
const AUTH: &str = "provider.auth.subscribe";
const PROVIDERS: &str = "subscribeServerConfig";

fn providers(settings: &Value, names_homes: bool) -> Value {
    let listed = settings["providerInstances"].as_object().unwrap().iter();
    let provider = |(id, entry): (&String, &Value)| {
        let home = entry["config"]["homePath"].as_str().unwrap_or("/own");
        let key = match names_homes {
            true => format!("claude:home:{home}"),
            false => format!("claude:instance:{id}"),
        };
        json!({"instanceId": id, "continuation": {"groupKey": key}})
    };
    json!({"providers": listed.map(provider).collect::<Vec<_>>()})
}

fn statuses(settings: &Value, names_homes: bool) -> Value {
    json!({"type": "providerStatuses", "payload": providers(settings, names_homes)})
}

struct Host {
    fixture: Fixture,
    settings: Arc<Mutex<Value>>,
    refuses: Arc<AtomicBool>,
    silent: Arc<AtomicBool>,
    sign_in: Arc<Mutex<Option<&'static str>>>,
    threads: Arc<Mutex<Value>>,
    rebuilds: Arc<AtomicBool>,
    names_homes: Arc<AtomicBool>,
    run: Arc<Mutex<Value>>,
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
        let silent = Arc::new(AtomicBool::new(false));
        let (held, refusing, mute) = (settings.clone(), refuses.clone(), silent.clone());
        let sign_in: Arc<Mutex<Option<&'static str>>> = Arc::default();
        let phase = sign_in.clone();
        let threads = Arc::new(Mutex::new(json!([])));
        let listed = threads.clone();
        let rebuilds = Arc::new(AtomicBool::new(true));
        let names_homes = Arc::new(AtomicBool::new(true));
        let naming = names_homes.clone();
        let run = Arc::new(Mutex::new(settings.lock().unwrap().clone()));
        let (rebuilding, running) = (rebuilds.clone(), run.clone());
        let asked = Mutex::new(None);
        let fake = Fake::start(move |tag, payload, id| {
            let mut held = held.lock().unwrap();
            let refused = |text| json!({"_tag": "Fail", "error": {"message": text}});
            if tag == "server.getConfig" {
                return vec![if mute.load(Ordering::SeqCst) {
                    fail(id, refused("Cannot read"))
                } else {
                    ok(id, json!({"settings": *held}))
                }];
            }
            if tag == PROVIDERS {
                *asked.lock().unwrap() = Some(id.to_owned());
                let config = providers(&running.lock().unwrap(), naming.load(Ordering::SeqCst));
                return vec![chunk(
                    id,
                    vec![json!({"type": "snapshot", "config": config})],
                )];
            }
            if tag == SHELL {
                let shell = json!({"projects": [], "threads": *listed.lock().unwrap()});
                return vec![chunk(id, vec![json!({"snapshot": shell})])];
            }
            if tag == AUTH
                && payload["instanceId"] == "plain"
                && let Some(phase) = *phase.lock().unwrap()
            {
                return vec![chunk(id, vec![json!({"phase": phase, "methods": []})])];
            }
            let mutation = &payload["providerInstanceMutation"];
            if tag != "server.updateSettings" {
                return vec![fail(id, refused("No such call"))];
            }
            if refusing.load(Ordering::SeqCst) && mutation.is_object() {
                return vec![fail(id, refused("Cannot save"))];
            }
            if let Some(instance) = mutation["instanceId"].as_str() {
                held["providerInstances"][instance] = mutation["instance"].clone();
            }
            let saved = ok(id, json!({}));
            match &*asked.lock().unwrap() {
                Some(asked) if rebuilding.load(Ordering::SeqCst) => {
                    *running.lock().unwrap() = held.clone();
                    vec![
                        saved,
                        chunk(asked, vec![statuses(&held, naming.load(Ordering::SeqCst))]),
                    ]
                }
                _ => vec![saved],
            }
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
            silent,
            sign_in,
            threads,
            rebuilds,
            names_homes,
            run,
            fake,
        }
    }

    fn own(&self, name: &str) -> PathBuf {
        self.fixture.dir().join(name)
    }

    fn managed(&self, name: &str) -> PathBuf {
        self.own("meta")
            .join("harness")
            .join("instances")
            .join(name)
    }

    fn entry(&self, instance: &str) -> Value {
        self.settings.lock().unwrap()["providerInstances"][instance].clone()
    }

    fn set(&self, instance: &str, entry: Value) {
        self.settings.lock().unwrap()["providerInstances"][instance] = entry;
        if self.rebuilds.load(Ordering::SeqCst) {
            *self.run.lock().unwrap() = self.settings.lock().unwrap().clone();
        }
    }

    fn runs_what_was_saved(&self) -> Value {
        let settings = self.settings.lock().unwrap().clone();
        *self.run.lock().unwrap() = settings.clone();
        self.rebuilds.store(true, Ordering::SeqCst);
        settings
    }

    fn rebuilt(&self) {
        let settings = self.runs_what_was_saved();
        self.fake.push(PROVIDERS, vec![statuses(&settings, true)]);
    }

    fn saved(&self) -> Vec<String> {
        let sent = self.fake.payloads("server.updateSettings").into_iter();
        let mut saved: Vec<String> = sent
            .map(|payload| {
                let mutation = &payload["providerInstanceMutation"];
                assert_eq!(mutation["operation"], "upsert");
                mutation["instanceId"].as_str().unwrap().to_owned()
            })
            .collect();
        saved.sort();
        saved
    }

    async fn watched(&self, what: &str, done: impl Fn() -> bool) {
        let store = &self.fixture.store;
        let look = || self.tools.look(store, &self.homes, &self.client);
        tokio::select! {
            () = self.tools.keep(Duration::from_millis(10), look) => {}
            () = until(what.to_owned(), done) => {}
        }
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

fn lead_to(link: &Path, folder: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(folder, link).unwrap();
    #[cfg(windows)]
    crate::platform::junction(link, folder).unwrap();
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
    assert_eq!(
        host.entry("codex"),
        json!({"driver": "codex", "config": {"homePath": host.own("meta/harness/codex")}})
    );
    assert_eq!(
        host.entry("other")["config"]["homePath"],
        json!(host.own("d"))
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_later_change_reaches_every_account_and_moves_none_again() {
    let mut host = Host::new(accounts).await;
    assert_eq!(host.push().await, None);
    let moved = ["Work", "claudeAgent", "codex", "mine", "plain", "work"];
    assert_eq!(host.saved(), moved);
    let changed = |host: &Host, text: &str| {
        let write = |blocks: &Blocks| host.homes.write(blocks, &host.own(".codex"));
        let store = &host.fixture.store;
        let number = propose(store, vec![instruction("rules", text)]);
        store.approve("cli", number, write).unwrap();
        for file in [
            "codex-work/AGENTS.md",
            "codex-+work/AGENTS.md",
            "claude-mine/CLAUDE.md",
            "claude-plain/CLAUDE.md",
        ] {
            assert_eq!(read(&host.managed(file)), format!("{text}\n"));
        }
    };
    changed(&host, "First.");
    assert_eq!(host.push().await, None);
    host.homes = Homes::under(&host.own("meta"));
    host.homes.load(&host.fixture.store).unwrap();
    changed(&host, "Second.");
    assert_eq!(host.push().await, None);
    assert_eq!(read(&host.managed("codex-+work/auth.json")), "login b");
    assert_eq!(host.saved(), moved);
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
    let home = || host.entry("stuck")["config"]["homePath"].clone();
    host.refuses.store(true, Ordering::SeqCst);
    let error = host.push().await.expect("T3 refuses the home");
    assert!(error.contains("Cannot save"), "{error}");
    assert_eq!(home(), json!(host.own("b")));
    for state in states(&host.tools.outcome().mark(report.clone(), false)) {
        assert!(matches!(state, BlockState::Failed(reason) if reason == error));
    }
    host.refuses.store(false, Ordering::SeqCst);
    assert_eq!(host.push().await, None);
    assert_eq!(home(), json!(host.managed("codex-stuck")));
    holds(&host.managed("codex-stuck"), "AGENTS.md", "Test first.");
    let marked = host.tools.outcome().mark(report.clone(), false);
    assert_eq!(states(&marked), applied);

    host.silent.store(true, Ordering::SeqCst);
    let store = &host.fixture.store;
    host.tools.push(store, &host.homes, &host.client).await;
    for state in states(&host.tools.outcome().mark(report.clone(), false)) {
        assert!(matches!(state, BlockState::Failed(reason) if reason.contains("Cannot read")));
    }
    host.silent.store(false, Ordering::SeqCst);
    let landed = || host.tools.outcome().landed_everywhere();
    host.watched("the homes looked at again", landed).await;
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

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_account_t3_keeps_secret_stays_as_it_is_until_its_folder_can_be_read() {
    let hidden =
        |name: &str| json!([{"name": name, "value": "", "sensitive": true, "valueRedacted": true}]);
    let vault = json!([{"name": "CODEX_HOME", "sensitive": true,
        "value": {"provider": "vault", "reference": "home"}}]);
    let host = Host::new(|base| {
        json!({
            "one": {"driver": "codex", "environment": hidden("CODEX_HOME")},
            "two": {"driver": "claudeAgent", "environment": hidden("CLAUDE_CONFIG_DIR")},
            "three": {"driver": "claudeAgent", "environment": hidden(LOGIN),
                "config": {"homePath": base.own("c")}},
            "four": {"driver": "codex", "environment": vault},
            "named": {"driver": "codex", "environment": hidden("CODEX_HOME"),
                "config": {"homePath": base.own("a")}},
        })
    })
    .await;
    let before: Vec<Value> = ["one", "two", "three", "four"]
        .map(|i| host.entry(i))
        .into();
    let error = host.push().await.expect("the folders are secret");
    for text in [
        "one",
        "two",
        "three",
        "four",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        LOGIN,
    ] {
        assert!(error.contains(text), "{text}: {error}");
    }
    assert!(!error.contains("named"), "{error}");
    let after: Vec<Value> = ["one", "two", "three", "four"]
        .map(|i| host.entry(i))
        .into();
    assert_eq!(after, before);
    assert!(!host.managed("codex-one").exists() && !host.managed("claude-two").exists());
    assert!(!host.own(".claude").exists());
    assert_eq!(
        host.entry("named")["config"]["homePath"],
        json!(host.managed("codex-named"))
    );

    for (instance, name) in [
        ("one", "CODEX_HOME"),
        ("two", "CLAUDE_CONFIG_DIR"),
        ("three", LOGIN),
    ] {
        let mut entry = host.entry(instance);
        entry["environment"] =
            json!([{"name": name, "value": host.own("work"), "sensitive": false}]);
        host.set(instance, entry);
    }
    host.drop_entry("four");
    assert_eq!(host.push().await, None);
    let link = std::fs::read_link(host.managed("codex-one/auth.json")).unwrap();
    assert_eq!(link, host.own("work/auth.json"));
    for instance in ["two", "three"] {
        assert_eq!(login_of(&host, instance), json!(host.own("work")));
    }

    let mut entry = host.entry("three");
    entry["environment"] = hidden(LOGIN);
    host.set("three", entry.clone());
    host.take(&blocks("Later."));
    assert!(host.push().await.is_some());
    assert_eq!(host.entry("three"), entry);
    holds(&host.managed("claude-three"), "CLAUDE.md", "Later.");
}

fn login_of(host: &Host, instance: &str) -> Value {
    let entry = host.entry(instance);
    let mut variables = entry["environment"].as_array().unwrap().iter();
    let login = variables.find(|variable| variable["name"] == LOGIN);
    login.unwrap()["value"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_login_folder_named_by_the_person_survives_failed_saves_and_later_changes() {
    let login = |dir: Value| json!([{"name": LOGIN, "value": dir, "sensitive": false}]);
    let host = Host::new(|base| {
        json!({"mine": {"driver": "claudeAgent", "config": {"homePath": base.own("c")},
            "environment": login(json!(base.own("own")))}})
    })
    .await;
    host.refuses.store(true, Ordering::SeqCst);
    for _ in 0..2 {
        assert!(host.push().await.is_some());
    }
    host.refuses.store(false, Ordering::SeqCst);
    assert_eq!(host.push().await, None);
    assert_eq!(login_of(&host, "mine"), json!(host.own("own")));

    let next = format!("{}/", host.own("next").display());
    for named in [json!(next), json!("")] {
        let mut entry = host.entry("mine");
        entry["environment"] = login(named.clone());
        host.set("mine", entry);
        assert_eq!(host.push().await, None);
        assert_eq!(login_of(&host, "mine"), named);
        let mut entry = host.entry("mine");
        entry["environment"] = json!([]);
        host.set("mine", entry);
        assert_eq!(host.push().await, None);
        assert_eq!(login_of(&host, "mine"), named, "a lost variable comes back");
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn what_another_client_or_hand_changes_is_put_right_without_being_asked() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);
    let home = |instance: &str| host.entry(instance)["config"]["homePath"].clone();

    host.set(
        "mine",
        json!({"driver": "claudeAgent", "config": {"homePath": host.own("e")},
            "environment": host.entry("mine")["environment"]}),
    );
    host.set("work", json!({"driver": "claudeAgent"}));
    host.set(
        "codex",
        json!({"driver": "codex", "config": {"homePath": host.own("a")}}),
    );
    host.set(
        "new",
        json!({"driver": "codex", "config": {"homePath": host.own("b")}}),
    );
    std::fs::remove_dir_all(host.managed("codex-+work")).unwrap();
    std::fs::write(host.managed("claude-plain/CLAUDE.md"), "edited").unwrap();
    let right = || {
        home("mine") == json!(host.managed("claude-mine"))
            && home("work") == json!(host.managed("claude-work"))
            && home("codex") == json!(host.own("meta/harness/codex"))
            && home("new") == json!(host.managed("codex-new"))
            && !host.managed("codex-work").exists()
            && host.tools.outcome().landed_everywhere()
    };
    host.watched("every account in its home", right).await;
    assert_eq!(login_of(&host, "mine"), json!(host.own("e")));
    assert_eq!(login_of(&host, "work"), json!(""));
    for (home, file) in [
        ("claude-mine", "CLAUDE.md"),
        ("claude-work", "CLAUDE.md"),
        ("claude-plain", "CLAUDE.md"),
        ("codex-new", "AGENTS.md"),
        ("codex-+work", "AGENTS.md"),
    ] {
        holds(&host.managed(home), file, "Test first.");
    }
    assert_eq!(read(&host.managed("codex-+work/auth.json")), "login b");
    let thread = host.managed("codex-+work/sessions/2026/thread.jsonl");
    assert_eq!(read(&thread), "said before");

    let homes = &host.homes;
    let broken = homes.codex.join("AGENTS.md");
    std::fs::remove_file(&broken).unwrap();
    put(broken.join("in the way"), "");
    let store = &host.fixture.store;
    let number = propose(store, vec![instruction("rules", "Later.")]);
    let write = |blocks: &Blocks| homes.write(blocks, &host.own(".codex"));
    store.approve("cli", number, write).unwrap_err();
    assert!(!store.reconciled());
    std::fs::remove_dir_all(&broken).unwrap();
    host.watched("the homes written", || store.reconciled())
        .await;
    holds(&homes.codex, "AGENTS.md", "Test first.");
    holds(&host.managed("codex-new"), "AGENTS.md", "Test first.");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_home_inside_meta_harness_means_the_account_it_belongs_to() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);
    let point = |instance: &str, driver: &str, home: PathBuf| {
        host.set(
            instance,
            json!({"driver": driver, "config": {"homePath": home}}),
        );
    };
    point("twin", "codex", host.managed("codex-work"));
    point("named", "claudeAgent", host.managed("claude-mine"));
    point("person", "codex", host.own("meta/harness/codex"));
    assert_eq!(host.push().await, None);
    host.drop_entry("work");
    host.drop_entry("mine");
    assert_eq!(host.push().await, None);
    assert!(!host.managed("codex-work").exists() && !host.managed("claude-mine").exists());
    let twin = host.managed("codex-twin");
    assert_eq!(read(&twin.join("auth.json")), "login a");
    let thread = twin.join("sessions/2026/thread.jsonl");
    assert_eq!(read(&thread), "said before");
    assert_eq!(login_of(&host, "named"), json!(host.own("c")));
    let login = std::fs::read_link(host.managed("codex-person/auth.json")).unwrap();
    assert_eq!(login, host.own(".codex/auth.json"));

    point("ghost", "codex", host.managed("codex-work"));
    let error = host.push().await.expect("nobody knows that login");
    assert!(error.contains("ghost"), "{error}");
    assert_eq!(
        host.entry("ghost")["config"]["homePath"],
        json!(host.managed("codex-work"))
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn threads_and_logins_found_in_a_managed_home_are_never_removed() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    let work = host.managed("codex-work");
    put(work.join("sessions/2027/only.jsonl"), "only here");
    std::fs::create_dir_all(work.join("archived_sessions")).unwrap();
    let error = host.push().await.expect("threads are in the way");
    assert!(error.contains("codex-work/sessions"), "{error}");
    assert_eq!(host.entry("work")["config"]["homePath"], "~/a/");

    let mine = host.managed("claude-mine");
    put(mine.join(".credentials.json"), "signed in here");
    host.drop_entry("work");
    host.drop_entry("mine");
    for _ in 0..2 {
        assert_eq!(host.push().await, None);
        let left = |home: &Path| {
            let entries = std::fs::read_dir(home).unwrap();
            let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
            names.collect::<Vec<_>>()
        };
        assert_eq!(left(&work), ["sessions"]);
        assert_eq!(left(&mine), [".credentials.json"]);
        for (instance, home, name) in [
            ("work", &work, "sessions"),
            ("mine", &mine, ".credentials.json"),
        ] {
            let told = host.homes.left_by(instance).expect("the person is told");
            let holds = format!("{} still holds {name}.", home.display());
            assert!(told.contains(&holds), "{told}");
        }
    }
    assert_eq!(read(&work.join("sessions/2027/only.jsonl")), "only here");
    assert_eq!(read(&mine.join(".credentials.json")), "signed in here");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_instance_leaves_nothing_its_harness_wrote_beside_the_threads() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);
    let (work, mine) = (host.managed("codex-work"), host.managed("claude-mine"));
    let codex = [
        "history.jsonl",
        "log/codex-tui.log",
        "cache/codex_apps_tools/0a1b.json",
        "models_cache.json",
        "state_5.sqlite",
        "state_5.sqlite-wal",
        "logs_12.sqlite-shm",
        "memories_v2_1.sqlite",
        "shell_snapshots/019b4c1e-7a10-7cc3-9f3a-0c5a4b6d7e8f.17.sh",
        "skills/.system/one/SKILL.md",
        ".tmp/plugins/one.json",
        ".tmp/.staging.lock",
        ".tmp/.staging/marketplace-macos-Y7zXwk/.lock",
        ".tmp/plugins-clone-5XKzzR/.git/HEAD",
        "tmp/arg0-macos/codex-arg0zAJajC/.lock",
    ];
    let claude = [
        "history.jsonl",
        ".claude.json",
        ".claude.json.backup",
        ".claude.json.backup.1797961932290",
        "backups/.claude.json.backup.1",
        "plugins/store/cc-plugin-agents-md_builtin-b049b47b3618.json",
        "plugins/store/cc-plugin-agents-md_builtin-b049b47b3618.json.tmp.491256dd",
        "sessions/4711.json",
        "sessions/4711.0a1b.key",
        "shell-snapshots/snapshot-zsh-vqsznvoraujg.sh",
        "shell-snapshots/snapshot-bash-1797961932290-a1b2c3.sh",
        "session-env/019b4c1e-7a10-7cc3-9f3a-0c5a4b6d7e8f/sessionstart-hook-0.sh",
        "cache/changelog.md",
        "paste-cache/0a1b2c3d4e5f6a7b.txt",
        "debug/019b4c1e-7a10-7cc3-9f3a-0c5a4b6d7e8f.txt",
        "usage-data/report.html",
        "usage-data/facets/019b4c1e-7a10-7cc3-9f3a-0c5a4b6d7e8f.json",
    ];
    let wrote = || {
        for name in codex {
            put(work.join(name), "{}");
        }
        for name in claude {
            put(mine.join(name), "{}");
        }
    };
    wrote();
    assert_eq!(host.push().await, None);
    assert!(codex.iter().all(|name| work.join(name).is_file()));
    assert!(claude.iter().all(|name| mine.join(name).is_file()));

    host.drop_entry("work");
    host.drop_entry("mine");
    for _ in 0..2 {
        assert_eq!(host.push().await, None);
        assert!(!work.exists() && !mine.exists());
        assert_eq!(host.homes.left_by("work"), None);
        wrote();
    }

    let unknown = [
        work.join("state_of_work.sqlite"),
        work.join("state_5.sqlite.mine"),
        work.join("rules/default.rules"),
        work.join("attachments/one/pasted.txt"),
        work.join("memories/MEMORY.md"),
        work.join("log/notes.txt"),
        work.join("shell_snapshots/one.sh"),
        mine.join("history.md"),
        mine.join("agent-memory/reviewer/MEMORY.md"),
        mine.join("cache/mine.json"),
        mine.join("debug/one.txt"),
        mine.join("session-env/one/sessionstart-hook-0.sh"),
        mine.join("usage-data/notes.md"),
        mine.join("usage-data/facets/notes.json"),
    ];
    for file in &unknown {
        put(file.clone(), "nobody knows");
    }
    assert_eq!(host.push().await, None);
    assert!(unknown.iter().all(|file| read(file) == "nobody knows"));
    let told = host.homes.left_by("work").unwrap();
    let holds = "still holds attachments, log, memories, rules, shell_snapshots, \
                 state_5.sqlite.mine, state_of_work.sqlite.";
    assert!(told.contains(holds), "{told}");
    let told = host.homes.left_by("mine").unwrap();
    assert!(
        told.contains(
            "still holds agent-memory, cache, debug, history.md, session-env, usage-data."
        ),
        "{told}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_follows_no_link_out_of_the_home_and_names_it() {
    let host = Host::new(accounts).await;
    assert_eq!(host.push().await, None);
    let (work, mine) = (host.managed("codex-work"), host.managed("claude-mine"));
    let person = host.own("elsewhere");
    let files = [
        ".system/one/SKILL.md",
        "store/cc-plugin-a_builtin-b049.json",
        ".claude.json.backup.1",
        "one.json",
    ];
    for file in files {
        put(person.join(file), "{}");
    }
    let lead = |link: PathBuf| {
        let _ = std::fs::remove_dir(&link);
        lead_to(&link, &person);
    };
    host.drop_entry("work");
    host.drop_entry("mine");
    for name in ["skills", "cache", "state_5.sqlite"] {
        std::fs::remove_dir_all(work.join(name)).ok();
        lead(work.join(name));
    }
    for name in ["plugins", "backups", "debug", "history.jsonl"] {
        lead(mine.join(name));
    }
    std::fs::create_dir_all(work.join(".tmp/plugins")).unwrap();
    lead(work.join(".tmp/plugins/deep"));
    assert!(work.join(".meta-harness-skills.json").is_file());
    assert_eq!(host.push().await, None);
    assert!(!work.join(".tmp").exists());
    for file in files {
        assert_eq!(read(&person.join(file)), "{}", "{file}");
    }
    let told = host.homes.left_by("work").unwrap();
    assert!(
        told.contains("still holds cache, skills, state_5.sqlite."),
        "{told}"
    );
    let told = host.homes.left_by("mine").unwrap();
    let holds = "still holds backups, debug, history.jsonl, plugins.";
    assert!(told.contains(holds), "{told}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_id_used_with_both_harnesses_names_both_homes_it_left() {
    let host = Host::new(accounts).await;
    let (claude, codex) = (host.managed("claude-work"), host.managed("codex-work"));
    put(claude.join(".credentials.json"), "signed in here");
    host.drop_entry("work");
    put(codex.join("sessions/one.jsonl"), "said here");
    assert_eq!(host.push().await, None);
    let told = host.homes.left_by("work").unwrap();
    for (home, name) in [(claude, ".credentials.json"), (codex, "sessions")] {
        let holds = format!("{} still holds {name}.", home.display());
        assert!(told.contains(&holds), "{told}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_state_with_a_sign_in_or_servers_stays_with_its_backups() {
    let host = Host::new(accounts).await;
    let mine = host.managed("claude-mine");
    let account = json!({"firstStartTime": "2026-12-22T10:00:00.000Z",
        "firstStartVersion": "2.1.353", "machineID": "1", "seenNotifications": {},
        "hasResetAutoModeOptInForDefaultOffer": true,
        "migrationVersion": 1, "pluginUsage": {"one@builtin": {"usageCount": 1}},
        "oauthAccount": {"emailAddress": "a@b.c"}, "userID": "1", "env": {},
        "customApiKeyResponses": {"approved": ["end"]}, "mcpServers": {},
        "projects": {"/p": {"history": [{"display": "a prompt"}], "mcpServers": {},
            "allowedTools": [], "hasTrustDialogAccepted": true}}});
    let server = json!({"docs": {"command": "private-command"}});
    let state = mine.join(".claude.json");
    let backup = mine.join("backups/.claude.json.backup.7");
    host.drop_entry("mine");
    for (now, before, stays) in [
        (account.to_string(), account.to_string(), false),
        (
            json!({"primaryApiKey": "private-key"}).to_string(),
            account.to_string(),
            true,
        ),
        (
            account.to_string(),
            json!({"primaryApiKey": "private-key"}).to_string(),
            true,
        ),
        (
            json!({"mcpServers": server}).to_string(),
            account.to_string(),
            true,
        ),
        (
            json!({"projects": {"/p": {"mcpServers": server}}}).to_string(),
            account.to_string(),
            true,
        ),
        (
            json!({"new": [{"refreshToken": "private-token"}]}).to_string(),
            account.to_string(),
            true,
        ),
        (
            json!({"env": {"ANTHROPIC_API_KEY": "private-key"}}).to_string(),
            account.to_string(),
            true,
        ),
        (
            account.to_string(),
            json!({"notes": "private-word"}).to_string(),
            true,
        ),
        (
            json!({"projects": {"/p": {"notes": "private-word"}}}).to_string(),
            account.to_string(),
            true,
        ),
        (
            json!({"userID": "1".repeat(5 * 1024 * 1024)}).to_string(),
            account.to_string(),
            true,
        ),
        (
            "{\"primaryApiKey\": \"private-".to_owned(),
            account.to_string(),
            true,
        ),
    ] {
        put(&state, &now);
        put(&backup, &before);
        assert_eq!(host.push().await, None);
        assert_eq!((state.exists(), backup.exists()), (stays, stays), "{now}");
        let told = host.homes.left_by("mine");
        assert_eq!(told.is_some(), stays, "{told:?}");
        if let Some(told) = told {
            assert!(
                told.contains("still holds .claude.json, backups."),
                "{told}"
            );
            assert!(!told.contains("private"), "{told}");
        }
    }
    put(&state, "{}");
    put(&backup, "{}");
    let unknown = [
        ".claude.json.notes",
        ".claude.json.backup.mine",
        ".claude.json.personal/one",
        ".claude.json.backup.8/one",
        "backups/notes.md",
        "plugins/installed_plugins.json",
        "plugins/store/mine.json",
        "jobs/one.json",
    ];
    for name in unknown {
        put(mine.join(name), "{}");
    }
    assert_eq!(host.push().await, None);
    assert!(!state.exists() && !backup.exists());
    assert!(unknown.iter().all(|name| mine.join(name).is_file()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_home_another_provider_may_still_use_is_not_swept_and_says_why() {
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);
    let work = host.managed("codex-work");
    put(work.join("history.jsonl"), "a prompt");
    host.drop_entry("work");
    let untouched = || {
        read(&work.join("history.jsonl")) == "a prompt"
            && read(&work.join("AGENTS.md")) == "Test first.\n"
            && std::fs::symlink_metadata(work.join("auth.json")).is_ok()
    };
    let hidden = json!([{"name": "CODEX_HOME", "value": "", "sensitive": true,
        "valueRedacted": true}]);
    host.set("other", json!({"driver": "codex", "environment": hidden}));
    assert!(host.push().await.unwrap().contains("CODEX_HOME"));
    assert!(untouched());
    let told = host.homes.left_by("work").unwrap();
    assert!(
        told.contains("keeps CODEX_HOME of the provider other secret"),
        "{told}"
    );

    let named = json!([{"name": "MY_CODEX", "value": work.join("deeper"), "sensitive": false}]);
    host.set("other", json!({"driver": "cursor", "environment": named}));
    assert_eq!(host.push().await, None);
    assert!(untouched());
    let told = host.homes.left_by("work").unwrap();
    assert!(
        told.contains("because the provider other uses it"),
        "{told}"
    );

    lead_to(&host.own("mine"), &work);
    host.set(
        "other",
        json!({"driver": "cursor", "config": {"homePath": "~/mine"}}),
    );
    assert_eq!(host.push().await, None);
    assert!(untouched());
    let link = host.own("mine");
    std::fs::remove_file(&link)
        .or_else(|_| std::fs::remove_dir(&link))
        .unwrap();

    let key = json!([{"name": "OPENAI_API_KEY", "value": "", "sensitive": true,
        "valueRedacted": true}]);
    host.set("other", json!({"driver": "cursor", "environment": key}));
    assert_eq!(host.push().await, None);
    assert!(!work.exists());
    assert_eq!(host.homes.left_by("work"), None);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_cannot_be_cleared_stops_no_other_and_is_told() {
    use std::os::unix::fs::PermissionsExt;
    let host = Host::new(accounts).await;
    host.take(&blocks("Test first."));
    assert_eq!(host.push().await, None);
    let (work, mine) = (host.managed("codex-work"), host.managed("claude-mine"));
    let (old, shut) = (host.managed("claude-a"), host.managed("claude-b"));
    put(old.join(".meta-harness-skills.json"), "damaged");
    put(old.join("history.jsonl"), "a prompt");
    put(shut.join("notes.md"), "the person's");
    let mode = |mode| std::fs::set_permissions(&shut, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o300);
    host.drop_entry("work");
    host.drop_entry("mine");
    let told = host.homes.left_by("work").unwrap();
    assert!(told.contains("is not cleared yet"), "{told}");
    assert_eq!(host.push().await, None);
    assert!(!work.exists() && !mine.exists() && !old.join("history.jsonl").exists());
    let told = host.homes.left_by("a").unwrap();
    assert!(
        told.contains("still holds .meta-harness-skills.json."),
        "{told}"
    );
    assert!(
        told.contains("It is not cleared yet, so Meta-Harness tries again."),
        "{told}"
    );
    let told = host.homes.left_by("b").unwrap();
    assert!(told.contains("Could not read"), "{told}");
    mode(0o700);
    assert_eq!(host.push().await, None);
    let told = host.homes.left_by("b").unwrap();
    assert!(told.contains("still holds notes.md."), "{told}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_codex_t3_runs_itself_loses_the_links_to_what_no_longer_applies() {
    let host = Host::new(|base| {
        put(base.own("a/config.toml"), "model = \"own\"");
        json!({"work": {"driver": "codex",
            "config": {"homePath": base.own("a"), "setupMode": "managed"}}})
    })
    .await;
    let shadow = host.own("meta/t3/userdata/providers/codex/work/shadow");
    std::fs::create_dir_all(&shadow).unwrap();
    for name in ["config.toml", "sessions"] {
        std::os::unix::fs::symlink(host.own("a").join(name), shadow.join(name)).unwrap();
    }
    put(shadow.join("models.json"), "T3's own");
    host.refuses.store(true, Ordering::SeqCst);
    assert!(host.push().await.is_some());
    assert!(
        shadow.join("config.toml").exists(),
        "T3 still runs the old home"
    );
    host.refuses.store(false, Ordering::SeqCst);
    assert_eq!(host.push().await, None);
    assert!(std::fs::symlink_metadata(shadow.join("config.toml")).is_err());
    assert!(shadow.join("sessions").exists() && shadow.join("models.json").exists());
    assert_eq!(read(&host.own("a/config.toml")), "model = \"own\"");
}

#[test]
fn the_homes_the_service_inherits_are_absolute_and_keep_how_they_are_written() {
    let person = |codex: Option<&str>, claude: Option<&str>| {
        let person = Person::new(
            Some("/me".into()),
            codex.map(Into::into),
            claude.map(Into::into),
        );
        let person = person.unwrap();
        (person.codex, person.claude)
    };
    let here = std::env::current_dir().unwrap();
    let claude = |dir: &str| Some(here.join(dir).to_string_lossy().into_owned());
    assert_eq!(
        person(Some("own"), Some("mine")),
        (here.join("own"), claude("mine"))
    );
    let unset = (
        std::path::absolute("/me/.codex").unwrap(),
        Some(String::new()),
    );
    assert_eq!(person(Some(""), Some("")), unset);
    let absolute = here.join("mine").to_string_lossy().into_owned() + "/";
    assert_eq!(person(None, Some(&absolute)).1, Some(absolute));
}

fn one_account(base: &Accounts) -> Value {
    json!({"plain": {"driver": "claudeAgent", "config": {"homePath": base.own("c")}}})
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_moves_to_its_home_only_once_its_sign_in_has_ended() {
    let host = Host::new(one_account).await;
    for phase in ["starting", "waiting", "verifying"] {
        *host.sign_in.lock().unwrap() = Some(phase);
        let why = host.push().await.expect("the home waits");
        assert!(why.contains("sign-in of plain"), "{phase}: {why}");
        assert!(!host.saved().contains(&"plain".to_owned()), "{phase}");
    }
    *host.sign_in.lock().unwrap() = None;
    assert_eq!(host.push().await, None);
    assert!(host.saved().contains(&"plain".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_counts_as_moved_once_t3_runs_it_from_its_new_home() {
    let host = Host::new(one_account).await;
    host.rebuilds.store(false, Ordering::SeqCst);
    let store = &host.fixture.store;
    let mut look = std::pin::pin!(host.tools.look(store, &host.homes, &host.client));
    let saved = until("the new home is saved".to_owned(), || {
        host.saved().contains(&"plain".to_owned())
    });
    tokio::select! {
        _ = &mut look => panic!("T3 still runs the account from its old home"),
        () = saved => {}
    }
    let early = tokio::time::timeout(Duration::from_millis(200), &mut look).await;
    assert!(
        early.is_err(),
        "T3 still runs the account from its old home"
    );
    host.rebuilt();
    let done = tokio::time::timeout(Duration::from_secs(5), look).await;
    assert_eq!(done.expect("the look goes on").homes, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_moves_as_soon_as_no_thread_works_on_it() {
    let host = Host::new(one_account).await;
    let thread = |run: Value| {
        json!({"id": "t", "providerInstanceId": "plain", "activeRunId": run,
            "modelSelection": {"instanceId": "plain"}})
    };
    *host.threads.lock().unwrap() = json!([thread(json!("r"))]);
    let why = host.push().await.expect("the home waits");
    assert!(why.contains("at work on plain"), "{why}");
    assert!(!host.saved().contains(&"plain".to_owned()));
    let store = &host.fixture.store;
    let look = || host.tools.look(store, &host.homes, &host.client);
    let rested = async {
        host.fake.received(SHELL, 2).await;
        *host.threads.lock().unwrap() = json!([thread(Value::Null)]);
        host.fake.push(
            SHELL,
            vec![json!({"sequence": 2, "thread": thread(Value::Null)})],
        );
        until("the home is saved".to_owned(), || {
            host.saved().contains(&"plain".to_owned())
        })
        .await;
    };
    tokio::select! {
        () = host.tools.keep(Duration::from_secs(3600), look) => {}
        () = host.tools.look_after_work(&host.client) => {}
        () = rested => {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_ends_while_another_account_moves_frees_its_own_home() {
    let two = |base: &Accounts| {
        let mut accounts = one_account(base);
        accounts["second"] =
            json!({"driver": "claudeAgent", "config": {"homePath": base.own("s")}});
        accounts
    };
    let host = Host::new(two).await;
    host.rebuilds.store(false, Ordering::SeqCst);
    let thread = |run: Value| {
        json!({"id": "t", "providerInstanceId": "plain", "activeRunId": run,
            "modelSelection": {"instanceId": "plain"}})
    };
    *host.threads.lock().unwrap() = json!([thread(json!("r"))]);
    let store = &host.fixture.store;
    let look = || host.tools.look(store, &host.homes, &host.client);
    let saved = async |instance: &str| {
        until(format!("{instance} is saved"), || {
            host.saved().contains(&instance.to_owned())
        })
        .await;
    };
    let told = tokio::sync::Notify::new();
    let ended = async {
        host.tools.look_soon();
        saved("second").await;
        *host.threads.lock().unwrap() = json!([thread(Value::Null)]);
        let news = json!({"sequence": 2, "thread": thread(Value::Null)});
        host.fake.push(SHELL, vec![news]);
        told.notified().await;
        host.rebuilt();
        saved("plain").await;
    };
    let rests = |shell: &Value| !crate::thread_state::works_on(shell, "plain");
    tokio::select! {
        () = host.tools.keep(Duration::from_secs(3600), look) => {}
        () = host.tools.look_after_work(&host.client) => {}
        () = host.client.follow_shell(|shell| if rests(shell) { told.notify_one() }) => {}
        () = ended => {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_whose_home_t3_does_not_name_is_not_waited_for() {
    for listed in [false, true] {
        let host = Host::new(one_account).await;
        host.names_homes.store(false, Ordering::SeqCst);
        host.rebuilds.store(!listed, Ordering::SeqCst);
        if listed {
            let own = host.entry("plain");
            let mut run = host.run.lock().unwrap();
            for instance in ["codex", "claudeAgent"] {
                run["providerInstances"][instance] = own.clone();
            }
        }
        let moved = tokio::time::timeout(Duration::from_secs(5), host.push()).await;
        assert_eq!(moved.expect("the move ends at once"), None);
        assert!(host.saved().contains(&"plain".to_owned()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_t3_that_comes_back_during_a_move_frees_it_and_the_calls_behind_it() {
    let host = Host::new(one_account).await;
    host.rebuilds.store(false, Ordering::SeqCst);
    let store = &host.fixture.store;
    let mut look = std::pin::pin!(host.tools.look(store, &host.homes, &host.client));
    let saved = until("the new home is saved".to_owned(), || {
        host.saved().contains(&"plain".to_owned())
    });
    tokio::select! {
        _ = &mut look => panic!("T3 still runs the account from its old home"),
        () = saved => {}
    }
    let mut call = std::pin::pin!(host.client.using("plain"));
    assert!(call.as_mut().now_or_never().is_none());
    host.runs_what_was_saved();
    host.fake.drop_connection();
    let freed = async { tokio::join!(look, call) };
    let (looked, call) = super::within("the move and the call", freed).await;
    assert_eq!(looked.homes, None);
    call.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_moves_only_after_t3_took_the_change_before() {
    let host = Host::new(one_account).await;
    let own = host.entry("plain");
    assert_eq!(host.push().await, None);
    let saves = || host.saved().iter().filter(|id| *id == "plain").count();
    let asked = host.fake.payloads(PROVIDERS).len();
    host.rebuilds.store(false, Ordering::SeqCst);
    host.set("plain", own);
    let mut push = std::pin::pin!(host.push());
    tokio::select! {
        _ = &mut push => panic!("T3 has not taken the change before"),
        () = host.fake.received(PROVIDERS, asked + 1) => {}
    }
    let early = tokio::time::timeout(Duration::from_millis(200), &mut push).await;
    assert!(early.is_err() && saves() == 1, "the change before is open");
    host.rebuilt();
    assert_eq!(super::within("the move", push).await, None);
    assert_eq!(saves(), 2);
}
