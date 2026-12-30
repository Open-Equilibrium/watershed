use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::SinkExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;

use crate::AttachmentKind;
use crate::remote::traffic::{Counted, Heard, Line};
use crate::remote::{Host, connection_lost};

const SECOND: Duration = Duration::from_secs(1);
const GUARD: Duration = Duration::from_secs(600);
const MANY: usize = 8 * 1024 * 1024;

async fn carry(
    mut from: tokio::io::ReadHalf<DuplexStream>,
    mut to: tokio::io::WriteHalf<DuplexStream>,
    each_second: usize,
    dead: Arc<AtomicBool>,
) {
    let mut piece = vec![0; each_second / 10];
    while let Ok(count @ 1..) = from.read(&mut piece).await {
        sleep(SECOND.mul_f64(count as f64 / each_second as f64)).await;
        if dead.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if to.write_all(&piece[..count]).await.is_err() {
            break;
        }
    }
}

async fn linked(up: usize, down: usize, answer: String) -> (Host, Arc<AtomicBool>) {
    answering(up, down, move |_| vec![answer.clone()]).await
}

async fn answering(
    up: usize,
    down: usize,
    answers: impl Fn(&str) -> Vec<String> + Send + 'static,
) -> (Host, Arc<AtomicBool>) {
    let (client, near) = duplex(256 * 1024);
    let (far, server) = duplex(64 * 1024);
    let (near_out, near_in) = tokio::io::split(near);
    let (far_out, far_in) = tokio::io::split(far);
    let dead = Arc::new(AtomicBool::new(false));
    tokio::spawn(carry(near_out, far_in, up, dead.clone()));
    tokio::spawn(carry(far_out, near_in, down, dead.clone()));
    tokio::spawn(async move {
        let config = Some(crate::api::socket_config());
        let socket =
            tokio_tungstenite::accept_async_with_config(Counted::new(server), config).await;
        let (mut sink, mut line) = Line::split(socket.unwrap());
        let (out, mut outgoing) = tokio::sync::mpsc::channel::<Message>(256);
        let writer = tokio::spawn(async move {
            while let Some(message) = outgoing.recv().await {
                let _ = sink.send(message).await;
            }
        });
        while let Some(heard) = line.next().await {
            let sent = match heard {
                Heard::Text(asked) => answers(&asked).into_iter().map(Message::from).collect(),
                Heard::Beat => vec![Message::Ping(Vec::new().into())],
            };
            for message in sent {
                let _ = out.try_send(message);
            }
        }
        writer.abort();
    });
    (Host::over(client).await, dead)
}

async fn until_answered<T>(call: impl Future<Output = T>, meanwhile: impl Future) -> T {
    let both = async {
        tokio::pin!(call);
        tokio::select! {
            answer = &mut call => answer,
            _ = meanwhile => call.await,
        }
    };
    timeout(GUARD, both).await.expect("an answer in time")
}

async fn probed(host: &Host) {
    for _ in 0..40 {
        sleep(SECOND * 5).await;
        host.probe().await;
    }
}

#[tokio::test(start_paused = true)]
async fn both_sides_leave_a_link_that_is_busy_with_one_long_message() {
    let refused = json!({"id": 1, "error": "no"}).to_string();
    for (bytes, seconds) in [(MANY, 150), (MANY / 8, 128)] {
        let (host, _) = linked(bytes / seconds, MANY, refused.clone()).await;
        let (long, asked) = ("x".repeat(bytes), Instant::now());
        let answer = until_answered(host.lookup_repository(&long), probed(&host)).await;
        assert_eq!(answer.unwrap_err(), "no");
        assert!(asked.elapsed() > SECOND * 120, "{:?}", asked.elapsed());
    }

    let long = json!({"id": 1, "error": "x".repeat(MANY)}).to_string();
    for asks in [true, false] {
        let (host, _) = linked(MANY, MANY / 150, long.clone()).await;
        let asked = Instant::now();
        let meanwhile = async {
            if asks {
                probed(&host).await;
            }
        };
        let answer = until_answered(host.status(), meanwhile).await;
        assert_eq!(answer.unwrap_err().len(), MANY, "{asks}");
        assert!(asked.elapsed() > SECOND * 120, "{:?}", asked.elapsed());
    }
}

#[tokio::test(start_paused = true)]
async fn neither_waiting_frames_nor_more_probes_nor_small_calls_keep_a_dead_link() {
    let (client, server) = duplex(64 * 1024);
    let (held, wait) = tokio::sync::oneshot::channel::<()>();
    let peer = tokio::spawn(async move {
        let mut socket = tokio_tungstenite::accept_async(server).await.unwrap();
        for _ in 0..100 {
            let ping = Message::Ping(vec![0; 100].into());
            socket.send(ping).await.unwrap();
        }
        let _ = wait.await;
    });
    let host = Host::over(client).await;
    let asked = Instant::now();
    let status = async {
        host.probe().await;
        host.status().await
    };
    let (probes, calls) = (Cell::new(0), Cell::new(0));
    let busy = async {
        for _ in 0..20 {
            sleep(SECOND).await;
            host.probe().await;
            probes.set(probes.get() + 1);
            let unanswered = timeout(SECOND / 10, host.providers()).await.is_err();
            calls.set(calls.get() + usize::from(unanswered));
        }
    };
    let error = until_answered(status, busy).await.unwrap_err();
    assert!(connection_lost(&error), "{error}");
    let took = asked.elapsed();
    assert!(took >= SECOND * 5 && took < SECOND * 7, "{took:?}");
    let busy = (probes.get(), calls.get());
    assert!(busy.0 >= 4 && busy.1 >= 4, "{busy:?}");
    assert!(!peer.is_finished(), "the peer keeps the link open");
    drop(held);
}

#[tokio::test(start_paused = true)]
async fn an_upload_that_arrived_does_not_delay_the_end_of_a_dead_link() {
    let refused = json!({"id": 1, "error": "no"}).to_string();
    let (host, dead) = linked(MANY, MANY, refused).await;
    let answer = host.lookup_repository(&"x".repeat(MANY / 8)).await;
    assert_eq!(answer.unwrap_err(), "no");
    sleep(SECOND * 10).await;
    dead.store(true, Ordering::SeqCst);
    let asked = Instant::now();
    let error = until_answered(host.status(), host.probe()).await;
    let error = error.unwrap_err();
    assert!(connection_lost(&error), "{error}");
    let took = asked.elapsed();
    assert!(took >= SECOND * 5 && took < SECOND * 7, "{took:?}");
}

#[tokio::test(start_paused = true)]
async fn an_upload_in_two_pieces_keeps_its_link_whenever_they_are_sent() {
    let refused = |id: u64| json!({"id": id, "error": "no"}).to_string();
    for start in [0, 31, 60] {
        let (host, _) = linked(8 * 1024, MANY, refused(2)).await;
        sleep(SECOND * start + SECOND * 9 / 10).await;
        let piece = "x".repeat(60 * 1024);
        let first = host.lookup_repository(&piece);
        let second = async {
            sleep(SECOND / 5).await;
            host.lookup_repository(&piece).await
        };
        let probe = async {
            sleep(SECOND / 2).await;
            host.probe().await;
        };
        tokio::pin!(first);
        let both = async {
            tokio::select! {
                _ = &mut first => panic!("only the second is answered"),
                answer = second => answer,
            }
        };
        assert_eq!(
            until_answered(both, probe).await.unwrap_err(),
            "no",
            "{start}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_upload_whose_answers_never_arrive_postpones_the_end_only_so_far() {
    let (client, server) = duplex(64 * 1024);
    let peer = tokio::spawn(async move {
        let socket = tokio_tungstenite::accept_async(server).await.unwrap();
        let mut stream = socket.into_inner();
        let mut piece = vec![0; MANY / 1_000];
        while let Ok(1..) = stream.read(&mut piece).await {
            sleep(SECOND / 10).await;
        }
    });
    let host = Host::over(client).await;
    let (long, asked) = ("x".repeat(MANY * 2), Instant::now());
    let error = until_answered(host.lookup_repository(&long), probed(&host)).await;
    let error = error.unwrap_err();
    assert!(connection_lost(&error), "{error}");
    let took = asked.elapsed();
    assert!(took > SECOND * 10 && took < SECOND * 45, "{took:?}");
    assert!(!peer.is_finished(), "the upload was still going on");
}

#[tokio::test(start_paused = true)]
async fn a_client_that_says_nothing_is_let_go() {
    let (client, server) = duplex(64 * 1024);
    let request = "ws://localhost";
    let (accepted, silent) = tokio::join!(
        tokio_tungstenite::accept_async(Counted::new(server)),
        tokio_tungstenite::client_async(request, client),
    );
    let (_sink, mut line) = Line::split(accepted.unwrap());
    let asked = Instant::now();
    let beats = async {
        let mut beats = 0;
        while line.next().await.is_some() {
            beats += 1;
        }
        beats
    };
    let beats = timeout(GUARD, beats).await.expect("the end in time");
    assert!(beats >= 2, "{beats}");
    let took = asked.elapsed();
    assert!(took >= SECOND * 90 && took < SECOND * 92, "{took:?}");
    drop(silent);
}

#[tokio::test(start_paused = true)]
async fn the_tasks_of_a_thread_that_are_read_again_behind_a_slow_upload_arrive_after_it() {
    let (host, _) = answering(256 * 1024, MANY, |asked| {
        let id = serde_json::from_str::<Value>(asked).unwrap()["id"].clone();
        let tasks = |title: &str| {
            json!({"id": id, "ok": [{
                "id": "r1", "created_at": "made", "title": title, "enabled": true,
                "schedule": {"kind": "Webhook", "weekdays": []},
                "runtime_mode": "full-access", "last_run": "Never",
            }]})
        };
        let answers = match id.as_u64() {
            Some(3) => vec![tasks("before"), json!({"id": id, "end": null})],
            Some(5) => vec![tasks("now")],
            _ => vec![json!({"id": id, "ok": null})],
        };
        answers.iter().map(Value::to_string).collect()
    })
    .await;
    let host = host.for_liquid();
    let project = host.project("/work".as_ref()).await.unwrap();
    let thread = project.open("thread-1").await.unwrap();
    let mut before = thread.automations().await.unwrap();
    assert_eq!(before.current()[0].title, "before");
    assert!(before.changed().await.is_none());
    let (bytes, asked) = (vec![0; 3 * 1024 * 1024], Instant::now());
    let upload = host.upload_attachment(AttachmentKind::File, "a", "text/plain", &bytes);
    let again = async {
        sleep(SECOND).await;
        thread.automations().await
    };
    let (_, again) = timeout(GUARD, async { tokio::join!(upload, again) })
        .await
        .unwrap();
    assert_eq!(again.unwrap().current()[0].title, "now");
    assert!(asked.elapsed() > SECOND * 15, "{:?}", asked.elapsed());
}
