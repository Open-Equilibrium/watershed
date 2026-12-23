use std::sync::Arc;
use std::time::Duration;

use meta_harness_core::{AgentEvent, ItemDetail, ItemId, ItemKind, ThreadEvent, TurnId};

use crate::api::events::{BridgeEvent, BridgeEventKind};
use crate::stream::{
    Acknowledged, Credit, Generation, Items, Outbox, Sink, Unread, WINDOW, attach, follow_items,
    forward,
};

fn ev(event: AgentEvent) -> ThreadEvent {
    ThreadEvent { sequence: 1, event }
}

fn never() -> tokio::sync::mpsc::Receiver<ThreadEvent> {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    std::mem::forget(sender);
    receiver
}

fn started(item: u64) -> ThreadEvent {
    ev(AgentEvent::ItemStarted {
        turn: TurnId(1),
        item: ItemId(item),
        kind: ItemKind::CommandExecution,
        detail: ItemDetail::None,
        at_ms: None,
        attached: Default::default(),
    })
}

fn delta(item: u64, delta: &str) -> ThreadEvent {
    ev(AgentEvent::ContentDelta {
        item: ItemId(item),
        delta: delta.to_owned(),
    })
}

fn turn_completed() -> ThreadEvent {
    ev(AgentEvent::TurnCompleted {
        turn: TurnId(1),
        checkpoint: None,
    })
}

fn delta_at(sequence: u64, text: &str) -> BridgeEvent {
    BridgeEvent::from(ThreadEvent {
        sequence,
        event: AgentEvent::ContentDelta {
            item: ItemId(1),
            delta: text.to_owned(),
        },
    })
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(100)).await;
}

async fn within<T>(next: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(1), next)
        .await
        .expect("delivered within a second")
}

fn paused_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("runtime starts")
}

#[test]
fn forwards_streaming_text_once_its_window_passed() {
    let ms = Duration::from_millis;
    paused_runtime().block_on(async {
        let (events, receiver) = tokio::sync::mpsc::channel(16);
        let (delivered, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
        let start = tokio::time::Instant::now();
        tokio::spawn(forward(
            receiver,
            || std::future::ready(Some(never())),
            Arc::default(),
            move |event| {
                delivered
                    .send((start.elapsed(), event.kind, event.text))
                    .is_ok()
            },
        ));
        let streamed =
            |at, text: &str| Some((at, BridgeEventKind::ContentDelta, Some(text.to_owned())));
        events.send(delta(1, "Hel")).await.expect("sent");
        tokio::time::sleep(ms(30)).await;
        events.send(delta(1, "lo")).await.expect("sent");
        assert_eq!(within(deliveries.recv()).await, streamed(ms(50), "Hello"));
        tokio::time::sleep(ms(10)).await;
        events.send(delta(1, "!")).await.expect("sent");
        events.send(turn_completed()).await.expect("sent");
        assert_eq!(within(deliveries.recv()).await, streamed(ms(60), "!"));
        assert_eq!(
            within(deliveries.recv()).await,
            Some((ms(60), BridgeEventKind::TurnCompleted, None))
        );
    });
}

#[test]
fn deltas_before_during_and_after_a_recovery_snapshot_stay_apart() {
    let credit = Credit::default();
    let mut outbox = Outbox::default();
    outbox.admit(delta_at(1, "A"), &credit);
    credit.begin_snapshot();
    outbox.admit(delta_at(2, "B"), &credit);
    credit.end_snapshot(Some(2));
    outbox.admit(delta_at(3, "C"), &credit);
    let pending = outbox.pending.iter();
    let pending: Vec<_> = pending.filter_map(|event| event.text.as_deref()).collect();
    assert_eq!(pending, ["A", "B", "C"]);
}

#[test]
fn closing_the_credit_releases_every_forwarder_that_shares_it() {
    paused_runtime().block_on(async {
        let credit = Arc::new(Credit::default());
        let probe = Arc::new(());
        let (events, pending) = tokio::sync::mpsc::channel(4096);
        let (_idle, idle) = tokio::sync::mpsc::channel(16);
        let mut forwarding = Vec::new();
        for receiver in [pending, idle] {
            let held = probe.clone();
            forwarding.push(tokio::spawn(forward(
                receiver,
                || std::future::ready(Some(never())),
                credit.clone(),
                move |_event| {
                    let _held = &held;
                    true
                },
            )));
        }
        for item in 1..=WINDOW as u64 + 1 {
            events.send(started(item)).await.expect("sent");
        }
        settle().await;
        credit.close();
        drop(events);
        for forwarding in forwarding {
            tokio::time::timeout(Duration::from_secs(1), forwarding)
                .await
                .expect("each forwarder returns once the session closed")
                .expect("forward completes");
        }
        assert_eq!(
            Arc::strong_count(&probe),
            1,
            "every forwarder released its sink and its pending events"
        );
    });
}

#[test]
fn closing_the_credit_ends_a_resubscription_that_is_still_pending() {
    paused_runtime().block_on(async {
        let credit = Arc::new(Credit::default());
        let probe = Arc::new(());
        let held = probe.clone();
        let (entered, mut reached) = tokio::sync::mpsc::unbounded_channel();
        let (sender, receiver) = tokio::sync::mpsc::channel(16);
        let forwarding = tokio::spawn(forward(
            receiver,
            move || {
                let _ = entered.send(());
                let held = held.clone();
                async move {
                    let _held = held;
                    std::future::pending::<Option<tokio::sync::mpsc::Receiver<ThreadEvent>>>().await
                }
            },
            credit.clone(),
            |_event| true,
        ));
        drop(sender);
        within(reached.recv())
            .await
            .expect("the resubscription starts");
        credit.confirm(0);
        settle().await;
        assert!(
            !forwarding.is_finished(),
            "the resubscription is still pending"
        );
        credit.close();
        tokio::time::timeout(Duration::from_secs(1), forwarding)
            .await
            .expect("forward returns once the session closed, while the resubscription waits")
            .expect("forward completes");
        assert_eq!(
            Arc::strong_count(&probe),
            1,
            "the pending resubscription was released"
        );
    });
}

#[test]
fn events_other_than_partial_output_wait_for_liquid_and_are_never_dropped() {
    paused_runtime().block_on(async {
        let credit = Arc::new(Credit::default());
        let (events, receiver) = tokio::sync::mpsc::channel(4096);
        let (sender, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
        let resubscribe = || std::future::ready(Some(never()));
        let deliver = move |event: BridgeEvent| sender.send(event.item.unwrap().id).is_ok();
        tokio::spawn(forward(receiver, resubscribe, credit.clone(), deliver));
        for item in 1..=1000 {
            events.send(started(item)).await.expect("sent");
        }
        settle().await;
        let mut delivered = Vec::new();
        for applied in [0, 256u64, 512, 768] {
            credit.confirm(applied);
            settle().await;
            delivered.extend(std::iter::from_fn(|| deliveries.try_recv().ok()));
            let held = delivered.len() - applied as usize;
            assert!(held <= WINDOW, "the sink never holds more than the window");
        }
        assert_eq!(delivered, (1..=1000).collect::<Vec<i64>>());
    });
}

#[derive(Clone, Default)]
struct Recorder {
    items: Arc<std::sync::Mutex<Vec<i64>>>,
    errors: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Sink<i64> for Recorder {
    fn send(&self, item: i64) -> bool {
        self.items.lock().unwrap().push(item);
        true
    }

    fn fail(&self, error: String) -> bool {
        self.errors.lock().unwrap().push(error);
        true
    }
}

#[test]
fn a_stream_that_cannot_start_ends_with_its_refusal_as_its_error() {
    let sink = Recorder::default();
    let started = attach(sink.clone(), |mut deliver| {
        deliver(1);
        Ok(())
    });
    assert_eq!(started, Ok(()));
    let refused = attach(sink.clone(), |_| {
        Err("This subscription is not open.".to_owned())
    });
    assert_eq!(refused, Ok(()));
    assert_eq!(*sink.items.lock().unwrap(), [1]);
    assert_eq!(
        *sink.errors.lock().unwrap(),
        ["This subscription is not open."]
    );
}

struct Script(std::vec::IntoIter<Result<Option<u8>, String>>);

impl Items<u8> for Script {
    async fn next(&mut self) -> Result<Option<u8>, String> {
        match self.0.next() {
            Some(item) => item,
            None => std::future::pending().await,
        }
    }
}

struct Breaking(String, usize);

impl Items<String> for Breaking {
    async fn next(&mut self) -> Result<Option<String>, String> {
        self.1 = self
            .1
            .checked_sub(1)
            .ok_or("T3 closed the connection.".to_owned())?;
        Ok(Some(self.0.clone()))
    }
}

#[test]
fn a_reader_that_stalls_gets_no_more_than_its_window_also_from_a_stream_opened_again() {
    for (bytes, window) in [(10, WINDOW), (1 << 20, 8)] {
        paused_runtime().block_on(async {
            let credit = Arc::new(Credit::default());
            let unread = Unread::of(credit.clone());
            let (delivered, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
            let view = Generation::default();
            let mut ended = view.replace();
            let following = tokio::spawn(async move {
                let open = || {
                    std::future::ready(Ok(Acknowledged {
                        items: Breaking("a".repeat(bytes), 5),
                        size: String::len,
                        unread: unread.clone(),
                    }))
                };
                follow_items(&mut ended, open, |item| {
                    item.is_err() || delivered.send(()).is_ok()
                })
                .await;
            });
            let mut arrived = async || {
                tokio::time::sleep(Duration::from_secs(600)).await;
                std::iter::from_fn(|| deliveries.try_recv().ok()).count()
            };
            assert_eq!(arrived().await, window);
            assert_eq!(arrived().await, 0);
            credit.confirm(3);
            assert_eq!(arrived().await, 3);
            view.stop();
            within(following).await.unwrap();
        });
    }
}

#[test]
fn a_stream_says_what_broke_it_and_goes_on_once_that_passes() {
    let said = |error: &str| Err::<u8, _>(error.to_owned());
    let broken = |error: &str| Err(error.to_owned());
    let script = |items: Vec<Result<Option<u8>, String>>| Ok(Script(items.into_iter()));
    let mut openings = vec![
        script(vec![Ok(Some(1)), broken("T3 closed the connection.")]),
        Err("T3 is reconnecting; try again".to_owned()),
        script(vec![Ok(Some(2)), broken("No such command.")]),
        script(vec![Ok(Some(3))]),
    ]
    .into_iter();
    let mut got = Vec::new();
    paused_runtime().block_on(async {
        let (_open, mut ended) = tokio::sync::watch::channel(());
        follow_items(
            &mut ended,
            || std::future::ready(openings.next().unwrap()),
            |item| {
                got.push(item);
                true
            },
        )
        .await;
    });
    assert_eq!(
        got,
        [
            Ok(1),
            said("T3 closed the connection."),
            said("T3 is reconnecting; try again"),
            Ok(2),
            said("No such command."),
        ]
    );
    assert_eq!(openings.len(), 1);
}
