use super::*;
use meta_harness_core::{DeviceCall, DeviceCallRefusal, DeviceLine};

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
        self.device
            .take_device_call(&call.connection)
            .await
            .unwrap()
    }

    async fn hears_nothing(&mut self) {
        let heard = tokio::time::timeout(Duration::from_millis(300), self.calls.recv()).await;
        assert!(heard.is_err(), "{heard:?}");
    }

    async fn called(&mut self, host: &remote::Host, thread: &str) -> (DeviceLine, DeviceLine) {
        let (program, device) = tokio::join!(host.call_device(thread), self.take(thread));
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

    for thread in [plain.as_str(), "unknown"] {
        assert_eq!(refused(&local, thread).await, DeviceCallRefusal::NotPassed);
    }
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
    let flooded = loop {
        match tokio::join!(local.call_device(&phones), async {
            tokio::time::timeout(Duration::from_secs(1), phone.take(&phones)).await
        }) {
            (Ok(Ok(program)), Ok(device)) => open.push((program, device)),
            (Ok(Err(refusal)), _) => break refusal,
            (called, _) => panic!("{:?}", called.map(|called| called.err())),
        }
        assert!(open.len() < 50, "calls are limited");
    };
    assert_eq!(flooded, DeviceCallRefusal::Busy);
    drop(laptop.called(&local, &laptops).await);
    drop(open);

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
    assert_eq!(refused(&local, &phones).await, DeviceCallRefusal::NotPassed);
    let (mut again, _) = paired(&local, &url, "phone").await;
    assert_eq!(refused(&local, &phones).await, DeviceCallRefusal::NotPassed);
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
    assert_eq!(
        refused(&local, &laptops).await,
        DeviceCallRefusal::NotPassed
    );
}
