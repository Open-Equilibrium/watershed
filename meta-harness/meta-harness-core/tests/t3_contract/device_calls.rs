use super::*;
use meta_harness_core::{DeviceCall, DeviceCallRefusal, DeviceLine, UpdateTo};

const SOON: Duration = Duration::from_secs(10);
const LONG: usize = 3 * 1024 * 1024;

struct Paired {
    device: remote::Host,
    calls: remote::Stream<DeviceCall>,
}

async fn soon<T>(what: &str, step: impl Future<Output = T>) -> T {
    tokio::time::timeout(SOON, step)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

async fn connect(url: &str, token: &str, name: &str) -> Paired {
    let device = remote::Host::connect_to(url, token, name).await.unwrap();
    let calls = device.device_calls().await.unwrap();
    Paired { device, calls }
}

async fn paired(local: &remote::Host, url: &str, name: &str) -> (Paired, String) {
    let code = invite(local, ClientKind::Device, Access::Auto).await;
    let token = remote::pair(url, &code, name).await.unwrap().token;
    (connect(url, &token, name).await, token.to_string())
}

async fn begin(device: &remote::Host, repo: &Path, device_calls: bool) -> String {
    let begun = StartThread {
        device_calls,
        ..start("Go", Workspace::Checkout, Permissions::FullAccess)
    };
    let thread = device.project(repo).await.unwrap().start(begun).await;
    thread.unwrap().id().to_owned()
}

async fn refused(host: &remote::Host, thread: &str) -> DeviceCallRefusal {
    let called = soon("the refusal", host.call_device(thread)).await.unwrap();
    called.err().expect("the call is refused")
}

impl Paired {
    async fn take(&mut self, thread: &str) -> DeviceLine {
        let call = soon("the call", self.calls.recv()).await.unwrap().unwrap();
        assert_eq!(call.thread, thread);
        let taken = self.device.take_device_call(&call.connection);
        soon("the taken call", taken).await.unwrap()
    }

    async fn hears_nothing(&mut self) {
        let heard = tokio::time::timeout(Duration::from_millis(300), self.calls.recv()).await;
        assert!(heard.is_err(), "{heard:?}");
    }

    async fn called(&mut self, host: &remote::Host, thread: &str) -> (DeviceLine, DeviceLine) {
        let called = soon("the answered call", host.call_device(thread));
        let (program, device) = tokio::join!(called, self.take(thread));
        (program.unwrap().unwrap(), device)
    }
}

async fn read(line: &mut DeviceLine, bytes: usize) -> Vec<u8> {
    let mut heard = Vec::new();
    while heard.len() < bytes {
        let more = soon("more bytes", line.read()).await.unwrap();
        heard.extend(more.expect("the line stays open"));
    }
    heard
}

async fn ends(line: &mut DeviceLine) -> Vec<u8> {
    let mut rest = Vec::new();
    while let Ok(Some(more)) = soon("the end", line.read()).await {
        rest.extend(more);
    }
    rest
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_device_that_started_a_thread_gets_its_calls() {
    let dir = tempdir::Dir::new();
    let (home, repo) = (dir.path().join("a"), dir.path().join("repo"));
    seed_repo(&repo);
    let (service, local) = start_service(&home).await;
    let (_other_service, other) = start_service(&dir.path().join("b")).await;
    let port = remote_on_free(&local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let other_url = format!("ws://127.0.0.1:{}", remote_on_free(&other).await);
    let (mut phone, phone_token) = paired(&local, &url, "phone").await;
    let (mut laptop, laptop_token) = paired(&local, &url, "laptop").await;
    let (mut elsewhere, _) = paired(&other, &other_url, "laptop").await;

    let phones = begin(&phone.device, &repo, true).await;
    let laptops = begin(&laptop.device, &repo, true).await;
    let plain = begin(&laptop.device, &repo, false).await;
    let local_start = StartThread {
        device_calls: true,
        ..start("Go", Workspace::Checkout, Permissions::FullAccess)
    };
    let project = local.project(&repo).await.unwrap();
    let error = project.start(local_start).await.err().unwrap();
    assert!(error.contains("paired device"), "{error}");

    assert_eq!(refused(&local, &plain).await, DeviceCallRefusal::NotPassed);
    assert_eq!(refused(&local, "unknown").await, DeviceCallRefusal::Refused);
    for thread in [&phones, &laptops] {
        assert_eq!(refused(&other, thread).await, DeviceCallRefusal::NotPassed);
    }

    let (mut program, mut device) = phone.called(&local, &phones).await;
    laptop.hears_nothing().await;
    elsewhere.hears_nothing().await;
    let sent: Vec<u8> = (0..LONG).map(|at| (at % 251) as u8).collect();
    let (_, heard) = tokio::join!(
        async { program.write(&sent).await.unwrap() },
        read(&mut device, LONG)
    );
    assert!(heard == sent, "the request arrives whole");
    let (_, heard) = tokio::join!(
        async {
            device.write(&sent).await.unwrap();
            drop(device);
        },
        ends(&mut program)
    );
    assert!(
        heard == sent,
        "the answer arrives whole, then the call ends"
    );

    let calling = local.call_device(&phones);
    let stealing = async {
        let call = soon("the call", phone.calls.recv()).await.unwrap().unwrap();
        assert!(
            laptop
                .device
                .take_device_call(&call.connection)
                .await
                .is_err()
        );
        assert!(
            elsewhere
                .device
                .take_device_call(&call.connection)
                .await
                .is_err()
        );
        let line = phone
            .device
            .take_device_call(&call.connection)
            .await
            .unwrap();
        let again = phone.device.take_device_call(&call.connection).await;
        assert!(again.is_err(), "a call is taken once");
        line
    };
    let (program, mut device) = tokio::join!(calling, stealing);
    drop(program.unwrap().unwrap());
    assert!(
        ends(&mut device).await.is_empty(),
        "a program that left ends the call"
    );

    let mut open = Vec::new();
    for _ in 0..8 {
        open.push(phone.called(&local, &phones).await);
    }
    drop(laptop.called(&local, &laptops).await);
    let (ninth, _) = tokio::join!(phone.called(&local, &phones), async { drop(open) });
    drop(ninth);

    let (mut program, device) = phone.called(&local, &phones).await;
    program.write(b"asked").await.unwrap();
    drop((device, phone));
    assert!(
        ends(&mut program).await.is_empty(),
        "a lost device ends the call"
    );
    settle("away", async || {
        (refused(&local, &phones).await == DeviceCallRefusal::Away).then_some(())
    })
    .await;
    laptop.hears_nothing().await;

    let mut phone = connect(&url, &phone_token, "phone").await;
    let (_program, _device) = phone.called(&local, &phones).await;
    local.revoke_client("phone").await.unwrap();
    assert_eq!(refused(&local, &phones).await, DeviceCallRefusal::Refused);
    let (mut again, _) = paired(&local, &url, "phone").await;
    assert_eq!(refused(&local, &phones).await, DeviceCallRefusal::Refused);
    again.hears_nothing().await;

    let host_code = invite(&local, ClientKind::Host, Access::FullAccess).await;
    let host_token = remote::pair(&url, &host_code, "server")
        .await
        .unwrap()
        .token;
    let linked = remote::Host::connect_to(&url, &host_token, "server")
        .await
        .unwrap();
    assert!(linked.device_calls().await.is_err());
    assert!(linked.call_device(&laptops).await.is_err());
    assert!(laptop.device.call_device(&laptops).await.is_err());
    assert!(local.device_calls().await.is_err());
    for remote in [&linked, &laptop.device] {
        let refused = remote.update(UpdateTo::Newest).await.err().unwrap();
        assert!(refused.contains("may not make that call"), "{refused}");
    }

    drop((laptop, again, linked, local));
    service.stop().await;
    let (_service, local) = start_service(&home).await;
    settle("listening again", async || {
        let status = local.remote_status().await.unwrap().expect("still on");
        status.waiting.is_none().then_some(())
    })
    .await;
    let mut laptop = connect(&url, &laptop_token, "laptop").await;
    drop(laptop.called(&local, &laptops).await);
    let project = local.project(&repo).await.unwrap();
    let listed = project.threads().await.unwrap();
    let listed = listed.iter().find(|thread| thread.id == laptops).unwrap();
    project.delete(listed, false).await.unwrap();
    drop(laptop.called(&local, &laptops).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_made_from_a_device_s_thread_reaches_that_device_or_nothing() {
    let dir = tempdir::Dir::new();
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let (_service, local) = start_service(&dir.path().join("a")).await;
    let url = format!("ws://127.0.0.1:{}", remote_on_free(&local).await);
    let (mut phone, _) = paired(&local, &url, "phone").await;
    let (mut laptop, _) = paired(&local, &url, "laptop").await;
    let opened = async |host: &remote::Host, id: &str| {
        let project = host.project(&repo).await.unwrap();
        let thread = project.open(id).await.unwrap();
        wait(&thread, completed(1)).await;
        thread
    };
    let phones = begin(&phone.device, &repo, true).await;
    let plain = begin(&laptop.device, &repo, false).await;

    let source = opened(&phone.device, &phones).await;
    let side = source.side_chat(None).await.unwrap();
    let mine = source.fork(1, None).await.unwrap();
    for thread in [&side, &mine] {
        drop(phone.called(&local, thread).await);
    }
    let other = opened(&laptop.device, &phones).await;
    let theirs = other.fork(1, None).await.unwrap();
    let aside = other.side_chat(None).await.unwrap();
    let here = opened(&local, &phones).await.fork(1, None).await.unwrap();
    let middle = laptop.device.project(&repo).await.unwrap();
    let middle = middle.open(&theirs).await.unwrap();
    tell(&middle, "Go on").await;
    let turns = wait(&middle, completed(1)).await.turns;
    let next = middle
        .fork(turns.last().unwrap().number, None)
        .await
        .unwrap();
    let project = local.project(&repo).await.unwrap();
    let listed = project.threads().await.unwrap();
    let middle = listed.iter().find(|thread| thread.id == theirs).unwrap();
    project.delete(middle, false).await.unwrap();
    for (name, thread) in [
        ("a fork of a deleted fork", &next),
        ("a side chat", &aside),
        ("a local fork", &here),
        ("a deleted fork", &theirs),
    ] {
        let refusal = refused(&local, thread).await;
        assert_eq!(refusal, DeviceCallRefusal::Refused, "{name}");
    }
    let copy = opened(&laptop.device, &plain).await;
    let copy = copy.fork(1, None).await.unwrap();
    let listed = listed.iter().find(|thread| thread.id == plain).unwrap();
    project.delete(listed, false).await.unwrap();
    assert_eq!(refused(&local, &copy).await, DeviceCallRefusal::NotPassed);
    laptop.hears_nothing().await;
}

fn link_leads_to(dir: &Path, address: &str) {
    let store = rusqlite::Connection::open(dir.join("a/meta-harness.sqlite")).unwrap();
    let changed = store.execute("UPDATE host_link SET address = ?1", [address]);
    assert_eq!(changed, Ok(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_arrived_thread_reaches_the_workspace_there_only_once_its_source_said_it_is_free() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = super::handoff::linked_repos(dir.path()).await;
    let _ = link.b.1.project(&repo_b).await.unwrap();
    let url = format!("ws://127.0.0.1:{}", remote_on_free(&link.a.1).await);
    let (phone, _) = paired(&link.a.1, &url, "phone").await;
    let tied = begin(&phone.device, &repo_a, true).await;
    let plain = begin(&phone.device, &repo_a, false).await;
    let project = link.a.1.project(&repo_a).await.unwrap();
    let mut moved = Vec::new();
    for thread in [&tied, &plain] {
        let thread = project.open(thread).await.unwrap();
        wait(&thread, completed(1)).await;
        moved.push(super::handoff::depart(&link, &thread).await);
        link_leads_to(dir.path(), "ws://127.0.0.1:1");
    }
    for _ in 0..5 {
        for (what, thread) in [("tied", &moved[0]), ("plain", &moved[1])] {
            let refusal = refused(&link.b.1, thread).await;
            assert_eq!(refusal, DeviceCallRefusal::Refused, "{what}");
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    link_leads_to(dir.path(), &link.url_b);
    settle("the source says which thread is free", async || {
        (refused(&link.b.1, &moved[1]).await == DeviceCallRefusal::NotPassed).then_some(())
    })
    .await;
    let still = refused(&link.b.1, &moved[0]).await;
    assert_eq!(still, DeviceCallRefusal::Refused);
    settle("the source refuses the thread that left", async || {
        (refused(&link.a.1, &tied).await == DeviceCallRefusal::Refused).then_some(())
    })
    .await;
}

async fn peer_of(version: u32) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut asked = [0; 4096];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut asked).await;
            let refusal = format!(
                "HTTP/1.1 426 Upgrade Required\r\nmeta-harness-api: {version}\r\n\
                 content-length: 0\r\nconnection: close\r\n\r\n"
            );
            let _ = tokio::io::AsyncWriteExt::write_all(&mut socket, refusal.as_bytes()).await;
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tied_thread_moves_only_to_a_host_with_the_same_meta_harness_version() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = super::handoff::linked_repos(dir.path()).await;
    let _ = link.b.1.project(&repo_b).await.unwrap();
    let url = format!("ws://127.0.0.1:{}", remote_on_free(&link.a.1).await);
    let (phone, _) = paired(&link.a.1, &url, "phone").await;
    let project = link.a.1.project(&repo_a).await.unwrap();
    let begun = async |host: &remote::Host, device_calls: bool| {
        let begun = StartThread {
            device_calls,
            ..start("Go", worktree(), Permissions::FullAccess)
        };
        let thread = host.project(&repo_a).await.unwrap().start(begun).await;
        let thread = project.open(thread.unwrap().id()).await.unwrap();
        wait(&thread, completed(1)).await;
        thread
    };
    let tied = begun(&phone.device, true).await;
    let made = project.open(&tied.fork(1, None).await.unwrap()).await;
    let (made, plain) = (made.unwrap(), begun(&link.a.1, false).await);
    let environment = link.b.1.environment_id().await.unwrap();
    let reach = |address: &str| link_leads_to(dir.path(), address);
    for (address, reason) in [
        (peer_of(1).await, "an older Meta-Harness. Update"),
        (peer_of(9999).await, "Update Meta-Harness on this host"),
        ("ws://127.0.0.1:1".to_owned(), "Check that it runs"),
    ] {
        reach(&address);
        for thread in [&tied, &made] {
            let started = thread.handoff_start(&environment, None, None).await;
            let refusal = started.unwrap_err();
            assert!(refusal.contains(reason), "{refusal}");
            assert_eq!(thread.snapshot().await.unwrap().handoff, None);
        }
    }
    reach(&peer_of(1).await);
    super::handoff::depart(&link, &plain).await;
    reach(&link.url_b);
    super::handoff::depart(&link, &tied).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_start_of_a_device_keeps_its_thread_for_that_device_alone() {
    let dir = tempdir::Dir::new();
    let (home, repo) = (dir.path().join("a"), dir.path().join("repo"));
    seed_repo(&repo);
    let (_service, local) = start_service(&home).await;
    apply_sets(&local, "w1", vec![set_of("everyday", &["alpha"])]).await;
    let url = format!("ws://127.0.0.1:{}", remote_on_free(&local).await);
    let (mut phone, _) = paired(&local, &url, "phone").await;
    let (laptop, _) = paired(&local, &url, "laptop").await;
    let too_long = "x".repeat(200_000);
    let started = async |host: &remote::Host, id: &str, text: &str, device_calls: bool| {
        let begun = StartThread {
            thread: Some(id.to_owned()),
            device_calls,
            set: SetChoice::Id("everyday".to_owned()),
            ..start(text, Workspace::Checkout, Permissions::FullAccess)
        };
        let project = host.project(&repo).await.unwrap();
        project.start(begun).await.map(|_| ())
    };

    let own = "thread-0123456789abcdef01234567";
    let failed = started(&local, own, &too_long, false).await;
    assert!(failed.is_err());
    let taken = started(&phone.device, own, "Go", true).await;
    assert!(taken.is_err(), "a thread of the host's own is tied");
    assert_eq!(refused(&local, own).await, DeviceCallRefusal::NotPassed);

    let id = "thread-1123456789abcdef01234567";
    let failed = started(&phone.device, id, &too_long, true).await;
    assert!(failed.is_err());
    let project = local.project(&repo).await.unwrap();
    let listed = project.threads().await.unwrap();
    assert!(listed.iter().any(|thread| thread.id == id), "T3 has it");
    drop(phone.called(&local, id).await);
    for (host, device_calls) in [(&local, false), (&laptop.device, true)] {
        let taken = started(host, id, "Go", device_calls).await;
        assert!(taken.is_err(), "another start takes the thread");
    }
    let again = started(&phone.device, id, "Go", true).await;
    again.unwrap();
    drop(phone.called(&local, id).await);

    let id = "thread-2123456789abcdef01234567";
    let (gone, _) = paired(&local, &url, "gone").await;
    let ties = home.join("device-threads.json");
    let tied = async {
        while json_file(&ties)["threads"].get(id).is_none() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tokio::select! {
        _ = started(&gone.device, id, &too_long, true) => {}
        () = tied => {}
    }
    drop(gone);
    settle("the start of a device that left ends", async || {
        let listed = project.threads().await.unwrap();
        listed.iter().any(|thread| thread.id == id).then_some(())
    })
    .await;
    settle("its thread stays with that device", async || {
        (refused(&local, id).await == DeviceCallRefusal::Away).then_some(())
    })
    .await;

    let id = "thread-3123456789abcdef01234567";
    let thread = meta_harness_core::ThreadReference {
        environment: "elsewhere".to_owned(),
        thread: own.to_owned(),
        title: "Go".to_owned(),
    };
    let too_many = StartThread {
        thread: Some(id.to_owned()),
        device_calls: true,
        outgoing: meta_harness_core::Outgoing {
            threads: vec![thread; 1000],
            ..Default::default()
        },
        ..start("Go", Workspace::Checkout, Permissions::FullAccess)
    };
    let phones = phone.device.project(&repo).await.unwrap();
    assert!(phones.start(too_many).await.is_err());
    let here = started(&local, id, "Go", false).await;
    here.expect("T3 never had the thread, so no tie is left");
    assert_eq!(refused(&local, id).await, DeviceCallRefusal::NotPassed);
}
