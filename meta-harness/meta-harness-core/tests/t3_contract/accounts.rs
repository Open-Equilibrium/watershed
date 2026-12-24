use super::*;
use meta_harness_core::{InstanceChange, ModelChoice, NewInstance};

struct Accounts {
    home: PathBuf,
    own: PathBuf,
}

impl Accounts {
    fn own(&self, account: &str) -> PathBuf {
        self.own.join(account)
    }

    fn managed(&self, name: &str) -> PathBuf {
        self.home.join("harness/instances").join(name)
    }

    async fn store_like_t3(&self, account: &str) {
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/scripted_claude.py");
        let instance = json!({"driver": "claudeAgent", "enabled": true,
            "config": {"binaryPath": script, "homePath": self.own(account)}});
        let mutation = json!({"operation": "upsert", "instanceId": account, "instance": instance});
        let payload = json!({"patch": {}, "providerInstanceMutation": mutation});
        t3_call(&self.home, "server.updateSettings", payload).await;
        settle("listed by T3", async || {
            let config = t3_call(&self.home, "server.getConfig", json!({})).await;
            let mut providers = config["providers"].as_array().unwrap().iter();
            providers.find(|p| p["instanceId"] == account).map(drop)
        })
        .await;
    }

    fn stored(&self, account: &str) -> serde_json::Value {
        let settings = json_file(&self.home.join("t3/userdata/settings.json"));
        settings["providerInstances"][account].clone()
    }
}

fn put(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn turns(count: usize) -> impl Fn(&Snapshot) -> bool {
    move |s| {
        let ended = |status: TurnStatus| {
            !matches!(status, TurnStatus::Running) && status != TurnStatus::Queued
        };
        s.turns.iter().filter(|turn| ended(turn.status)).count() >= count
    }
}

fn said(snapshot: &Snapshot) -> serde_json::Value {
    let reply = secrets::reply(snapshot);
    serde_json::from_str(reply).unwrap_or_else(|e| panic!("{e}: {snapshot:#?}"))
}

fn on(account: &str, text: &str) -> StartThread {
    let model = ModelChoice {
        instance: account.to_owned(),
        model: "claude-sonnet-5-5".to_owned(),
        options: vec![],
    };
    StartThread {
        model,
        ..start(text, Workspace::Checkout, Permissions::FullAccess)
    }
}

async fn rules(host: &remote::Host, text: &str) {
    approve_rules(host, text).await.unwrap();
}

async fn approve_rules(host: &remote::Host, text: &str) -> Result<(), String> {
    let rules = Change::Instruction {
        name: "rules".to_owned(),
        text: Some(text.to_owned()),
    };
    let files = [("SKILL.md".to_owned(), "---\nname: ship\n---\n".to_owned())];
    let skill = Change::Skill {
        name: "ship".to_owned(),
        files: Some(files.into()),
    };
    let proposal = host.propose(text, vec![rules, skill]).await.unwrap();
    host.approve(proposal).await.map(drop)
}

#[tokio::test(flavor = "multi_thread")]
async fn every_account_of_a_provider_takes_the_blocks_and_keeps_its_login_and_threads() {
    let (dir, repo, home) = fixture();
    let accounts = Accounts {
        home,
        own: dir.path().join("own"),
    };
    let (service, host) = start_service(&accounts.home).await;
    for account in ["work", "second"] {
        put(accounts.own(account).join(".credentials.json"), account);
        put(accounts.own(account).join("CLAUDE.md"), "own rules");
        accounts.store_like_t3(account).await;
    }
    let start_on = async |host: &remote::Host, account: &str| {
        let project = host.project(&repo).await.unwrap();
        project.start(on(account, "hello")).await.unwrap()
    };
    let thread = start_on(&host, "work").await;
    let before = said(&wait(&thread, turns(1)).await);
    assert_eq!(before["home"], json!(accounts.own("work")));
    assert_eq!(before["rules"], "own rules");
    let id = thread.id().to_owned();
    drop((thread, host));
    service.stop().await;

    let (service, host) = start_service(&accounts.home).await;
    rules(&host, "Test first.").await;
    let work = accounts.managed("claude-work");
    let unused = async || {
        let mut statuses = host.provider_statuses().await.unwrap().into_iter();
        statuses.find(|s| s.instance == "work").unwrap().unused_home
    };
    assert_eq!(unused().await.unwrap().holds, ["CLAUDE.md"]);
    let read_it = InstanceChange::UnusedHomeRead;
    host.change_provider("work", read_it).await.unwrap();
    assert_eq!(unused().await, None);
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    tell(&thread, "again").await;
    let after = said(&wait(&thread, turns(2)).await);
    assert_eq!(
        after,
        json!({"home": work, "login": accounts.own("work"), "resumed": true,
            "rules": "Test first.\n"})
    );
    assert!(work.join("skills/ship/SKILL.md").is_file());

    let change = async |account: &str, change| host.change_provider(account, change).await.unwrap();
    let new = NewInstance {
        driver: "codex".to_owned(),
        name: None,
        home: Some(accounts.own("third").to_string_lossy().into_owned()),
        shadow_home: None,
    };
    change("third", InstanceChange::Add(new)).await;
    let third = accounts.managed("codex-third");
    assert_eq!(accounts.stored("third")["config"]["homePath"], json!(third));
    assert_eq!(read(third.join("AGENTS.md")), "Test first.\n");
    assert_eq!(
        std::fs::read_link(third.join("auth.json")).unwrap(),
        accounts.own("third").join("auth.json")
    );

    change("second", InstanceChange::Enable(false)).await;
    rules(&host, "Later.").await;
    change("second", InstanceChange::Enable(true)).await;
    let other = start_on(&host, "second").await;
    let other = said(&wait(&other, turns(1)).await);
    assert_eq!(
        (&other["login"], &other["rules"]),
        (&json!(accounts.own("second")), &json!("Later.\n"))
    );
    assert!(host.status().await.unwrap().reconciled);

    accounts.store_like_t3("late").await;
    let late = accounts.managed("claude-late");
    settle("in a home of its own", async || {
        host.provider_statuses().await.unwrap();
        (accounts.stored("late")["config"]["homePath"] == json!(late)).then_some(())
    })
    .await;
    assert_eq!(read(late.join("CLAUDE.md")), "Later.\n");

    host.sign_out("second").await.unwrap();
    assert!(!accounts.own("second").join(".credentials.json").exists());
    assert_eq!(read(accounts.own("work").join(".credentials.json")), "work");

    change("second", InstanceChange::Remove).await;
    change("third", InstanceChange::Remove).await;
    let own = late.join("notes.txt");
    std::fs::write(&own, "the person's").unwrap();
    let removed = host.change_provider("late", InstanceChange::Remove).await;
    let told = removed.unwrap_err();
    assert!(
        told.starts_with("The provider late is removed, but "),
        "{told}"
    );
    assert!(told.contains("still holds notes.txt."), "{told}");
    assert_eq!(read(own.clone()), "the person's");
    std::fs::remove_file(own).unwrap();
    assert!(accounts.stored("second").is_null() && accounts.stored("third").is_null());
    settle("without the homes of the removed", async || {
        host.provider_statuses().await.unwrap();
        let left = std::fs::read_dir(accounts.managed("")).unwrap();
        let left: Vec<PathBuf> = left.map(|entry| entry.unwrap().path()).collect();
        (left == [work.clone()]).then_some(())
    })
    .await;
    let kept = accounts.own("second");
    assert_eq!(read(kept.join("CLAUDE.md")), "own rules");
    let threads = std::fs::read_dir(kept.join("projects/repo")).unwrap();
    assert_eq!(threads.count(), 1);

    tell(&thread, "once more").await;
    let last = said(&wait(&thread, turns(3)).await);
    assert_eq!(
        (&last["resumed"], &last["rules"]),
        (&json!(true), &json!("Later.\n"))
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_started_or_told_something_while_its_home_moves_runs() {
    let (dir, repo, home) = fixture();
    let accounts = Accounts {
        home,
        own: dir.path().join("own"),
    };
    let (service, host) = start_service(&accounts.home).await;
    let project = host.project(&repo).await.unwrap();
    let saved = async |account: &str| {
        let managed = json!(accounts.managed(&format!("claude-{account}")));
        accounts.store_like_t3(account).await;
        host.provider_statuses().await.unwrap();
        let saving = async {
            while accounts.stored(account)["config"]["homePath"] != managed {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), saving)
            .await
            .expect("T3 saves the new home");
    };
    for account in ["one", "two", "three"] {
        put(accounts.own(account).join(".credentials.json"), account);
        saved(account).await;
        let thread = project.start(on(account, "hello")).await.unwrap();
        wait(&thread, completed(1)).await;
        saved(account).await;
        tell(&thread, "again").await;
        wait(&thread, completed(2)).await;
    }
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_home_moves_once_the_turn_on_it_has_ended() {
    let (dir, repo, home) = fixture();
    let accounts = Accounts {
        home,
        own: dir.path().join("own"),
    };
    let (service, host) = start_service(&accounts.home).await;
    let project = host.project(&repo).await.unwrap();
    let go = dir.path().join("go");
    assert!(Command::new("mkfifo").arg(&go).status().unwrap().success());
    put(accounts.own("work").join(".credentials.json"), "work");
    accounts.store_like_t3("work").await;
    let thread = project
        .start(on("work", &format!("wait for {}", go.display())))
        .await
        .unwrap();
    until_running(&thread).await;
    assert_refused(
        approve_rules(&host, "Test first.").await,
        "Proposal 1 is approved, but not every added provider has it yet, so Meta-Harness tries \
         again: A thread is at work on work, so its home is set up after it.",
    );
    assert_eq!(
        accounts.stored("work")["config"]["homePath"],
        json!(accounts.own("work"))
    );
    tokio::task::spawn_blocking(move || std::fs::write(go, "go").unwrap())
        .await
        .unwrap();
    let first = said(&wait(&thread, completed(1)).await);
    assert_eq!(first["home"], json!(accounts.own("work")));
    let managed = accounts.managed("claude-work");
    settle("in a home of its own", async || {
        (accounts.stored("work")["config"]["homePath"] == json!(managed)).then_some(())
    })
    .await;
    tell(&thread, "again").await;
    let second = said(&wait(&thread, completed(2)).await);
    assert_eq!(
        (&second["home"], &second["resumed"], &second["rules"]),
        (&json!(managed), &json!(true), &json!("Test first.\n"))
    );
    service.stop().await;
}
