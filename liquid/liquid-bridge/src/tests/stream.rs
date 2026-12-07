use std::sync::Arc;
use std::time::Duration;

use meta_harness_core::{AgentEvent, ItemDetail, ItemId, ItemKind, ThreadEvent, TurnId};

use crate::api::events::{BridgeEvent, BridgeEventKind};
use crate::stream::{Credit, Outbox, Sink, WINDOW, attach, forward};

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

fn pending_text(outbox: &Outbox) -> Vec<String> {
    outbox
        .pending
        .iter()
        .filter_map(|event| event.text.clone())
        .collect()
}

fn start_forwarding(
    credit: Arc<Credit>,
) -> (
    tokio::sync::mpsc::Sender<ThreadEvent>,
    tokio::sync::mpsc::UnboundedReceiver<BridgeEvent>,
) {
    let (events, receiver) = tokio::sync::mpsc::channel(4096);
    let (delivered, deliveries) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(forward(
        receiver,
        || std::future::ready(Some(never())),
        credit,
        move |event| delivered.send(event).is_ok(),
    ));
    (events, deliveries)
}

fn taken(deliveries: &mut tokio::sync::mpsc::UnboundedReceiver<BridgeEvent>) -> Vec<BridgeEvent> {
    std::iter::from_fn(|| deliveries.try_recv().ok()).collect()
}

fn kinds(events: &[BridgeEvent]) -> Vec<(BridgeEventKind, Option<i64>)> {
    events
        .iter()
        .map(|event| (event.kind, event.item.as_ref().map(|item| item.id)))
        .collect()
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(100)).await;
}

async fn within<T>(next: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(1), next)
        .await
        .expect("delivered within a second")
}

fn current_thread() -> tokio::runtime::Builder {
    tokio::runtime::Builder::new_current_thread()
}

fn paused_runtime() -> tokio::runtime::Runtime {
    current_thread()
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
fn deltas_on_either_side_of_a_recovery_snapshot_stay_apart() {
    let credit = Credit::default();
    let mut outbox = Outbox::default();
    outbox.admit(delta_at(1, "A"), &credit);
    credit.begin_snapshot();
    credit.end_snapshot(Some(1));
    outbox.admit(delta_at(2, "B"), &credit);
    assert_eq!(pending_text(&outbox), ["A", "B"]);
}

#[test]
fn deltas_taken_while_a_recovery_snapshot_is_taken_stay_apart() {
    let credit = Credit::default();
    let mut outbox = Outbox::default();
    credit.begin_snapshot();
    outbox.admit(delta_at(1, "A"), &credit);
    outbox.admit(delta_at(2, "B"), &credit);
    credit.end_snapshot(Some(2));
    assert_eq!(pending_text(&outbox), ["A", "B"]);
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
        let (events, mut deliveries) = start_forwarding(credit.clone());
        for item in 1..=1000 {
            events.send(started(item)).await.expect("sent");
        }
        settle().await;
        let mut delivered = taken(&mut deliveries);
        assert_eq!(
            delivered.len(),
            WINDOW,
            "the sink never holds more than the window unconfirmed"
        );
        for applied in [256u64, 512, 768] {
            credit.confirm(applied);
            settle().await;
            delivered.extend(taken(&mut deliveries));
        }
        let expected: Vec<_> = (1..=1000i64)
            .map(|item| (BridgeEventKind::ItemStarted, Some(item)))
            .collect();
        assert_eq!(
            kinds(&delivered),
            expected,
            "a queue past its bound waits for confirmations, in order, and drops nothing"
        );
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
