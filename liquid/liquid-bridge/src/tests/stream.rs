use std::sync::Arc;
use std::time::Duration;

use meta_harness_core::{
    AgentEvent, ItemDetail, ItemId, ItemKind, Snapshot, StreamPoint, ThreadEvent, TurnId,
};

use crate::api::events::{BridgeEvent, BridgeEventKind};
use crate::state::locked;
use crate::stream::{
    Acknowledged, Credit, Generation, Items, MOST_ANSWERED, Missed, Opened, Outbox, Readings, Sink,
    Unread, WINDOW, attach, connected, follow_items, follow_list, forward,
};

fn ev(event: AgentEvent) -> ThreadEvent {
    ThreadEvent { sequence: 1, event }
}

fn at(count: u64) -> StreamPoint {
    StreamPoint {
        stream: "stream".to_owned(),
        count,
    }
}

fn opened(events: tokio::sync::mpsc::Receiver<ThreadEvent>) -> Opened {
    Opened {
        point: Some(at(0)),
        events,
    }
}

fn never(_: Option<StreamPoint>) -> std::future::Pending<Option<(Missed, Opened)>> {
    std::future::pending()
}

fn started(item: u64) -> ThreadEvent {
    ev(AgentEvent::ItemStarted {
        turn: TurnId(1),
        item: ItemId(item),
        place: 1,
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

fn empty_snapshot() -> Snapshot {
    serde_json::from_value(serde_json::json!({
        "sequence": 9, "turns": [], "transcript": [], "requests": [],
        "handoff": null, "tools": null, "instructions": [], "activity": {"background": []},
    }))
    .expect("a snapshot")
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
            opened(receiver),
            never,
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
    let read = credit.read(
        || {
            outbox.admit(delta_at(2, "B"), &credit);
            Ok(2)
        },
        |sequence| *sequence,
    );
    assert_eq!(read, Ok(2));
    outbox.admit(delta_at(3, "C"), &credit);
    for later in [5, 7] {
        credit
            .read(|| Ok(later), |sequence| *sequence)
            .expect("read");
    }
    for (sequence, text) in [(4, "D"), (5, "E"), (6, "F"), (7, "G"), (8, "H"), (9, "I")] {
        outbox.admit(delta_at(sequence, text), &credit);
    }
    let pending = outbox.pending.iter();
    let pending: Vec<_> = pending.filter_map(|event| event.text.as_deref()).collect();
    assert_eq!(pending, ["A", "B", "CDE", "FG", "HI"]);
}

#[test]
fn answers_without_events_are_kept_in_little_and_still_part_the_deltas() {
    let credit = Credit::default();
    for sequence in 1..=1_000 {
        let read = credit.read(|| Ok(sequence), |sequence| *sequence);
        assert_eq!(read, Ok(sequence));
    }
    assert!(locked(&credit.reads).answered.len() <= MOST_ANSWERED);
    let mut outbox = Outbox::default();
    for sequence in [1, 2, 999, 1_000, 1_001, 1_002] {
        outbox.admit(delta_at(sequence, "x"), &credit);
    }
    let pending = outbox.pending.iter().map(|event| event.sequence);
    assert_eq!(pending.collect::<Vec<_>>(), [1, 2, 999, 1_000, 1_002]);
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
                opened(receiver),
                never,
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
            opened(receiver),
            move |_| {
                let _ = entered.send(());
                let held = held.clone();
                async move {
                    let _held = held;
                    never(None).await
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
        let deliver = move |event: BridgeEvent| sender.send(event.item.unwrap().id).is_ok();
        tokio::spawn(forward(opened(receiver), never, credit.clone(), deliver));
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

#[test]
fn a_lost_stream_goes_on_from_the_event_that_came_last() {
    paused_runtime().block_on(async {
        let (events, receiver) = tokio::sync::mpsc::channel(16);
        let (again, second) = tokio::sync::mpsc::channel(16);
        let (third, last) = tokio::sync::mpsc::channel(16);
        let snapshot = crate::convert::snapshot(empty_snapshot());
        let mut openings = vec![
            (
                Missed::Events(vec![turn_completed()]),
                Opened {
                    point: Some(at(4)),
                    events: second,
                },
            ),
            (Missed::Everything(Box::new(snapshot.clone())), opened(last)),
        ]
        .into_iter();
        let (asked, mut points) = tokio::sync::mpsc::unbounded_channel();
        let (delivered, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(forward(
            opened(receiver),
            move |point| {
                let _ = asked.send(point);
                std::future::ready(openings.next())
            },
            Arc::default(),
            move |event| {
                let item = event.item.map(|item| item.id);
                delivered.send((event.kind, item, event.snapshot)).is_ok()
            },
        ));
        let mut next = async || within(deliveries.recv()).await.expect("an event");
        for event in [
            started(1),
            ev(AgentEvent::AgentChanged),
            started(2),
            started(3),
        ] {
            events.send(event).await.expect("sent");
        }
        drop(events);
        for (kind, item) in [
            (BridgeEventKind::ItemStarted, Some(1)),
            (BridgeEventKind::AgentChanged, None),
            (BridgeEventKind::ItemStarted, Some(2)),
            (BridgeEventKind::ItemStarted, Some(3)),
            (BridgeEventKind::TurnCompleted, None),
            (BridgeEventKind::AgentChanged, None),
        ] {
            assert_eq!(next().await, (kind, item, None));
        }
        assert_eq!(within(points.recv()).await, Some(Some(at(3))));
        again.send(started(4)).await.expect("sent");
        drop(again);
        assert_eq!(next().await, (BridgeEventKind::ItemStarted, Some(4), None));
        assert_eq!(
            next().await,
            (BridgeEventKind::FellBehind, None, Some(snapshot)),
            "what the host no longer remembers comes whole, and only once"
        );
        assert_eq!(within(points.recv()).await, Some(Some(at(5))));
        third.send(started(5)).await.expect("sent");
        assert_eq!(next().await, (BridgeEventKind::ItemStarted, Some(5), None));
    });
}

#[test]
fn a_long_absence_comes_back_in_order_as_fast_as_liquid_takes_it_and_loses_no_text() {
    paused_runtime().block_on(async {
        let credit = Arc::new(Credit::default());
        let (events, receiver) = tokio::sync::mpsc::channel(1);
        let (live, again) = tokio::sync::mpsc::channel(1);
        let missed = (1..=1_000).flat_map(|item| [started(item), delta(item, "text")]);
        let missed = Missed::Events(missed.collect());
        let mut opening = Some((missed, opened(again)));
        let (sender, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
        let deliver = move |event: BridgeEvent| {
            let item = event.item.map(|item| item.id);
            sender.send((event.kind, item)).is_ok()
        };
        let resubscribe = move |_| std::future::ready(opening.take());
        tokio::spawn(forward(
            opened(receiver),
            resubscribe,
            credit.clone(),
            deliver,
        ));
        drop(events);
        live.send(started(1_001)).await.expect("sent");
        let mut delivered = Vec::new();
        loop {
            settle().await;
            let before = delivered.len();
            delivered.extend(std::iter::from_fn(|| deliveries.try_recv().ok()));
            if delivered.len() == before {
                break;
            }
            assert!(delivered.len() - before <= WINDOW);
            credit.confirm(delivered.len() as u64);
        }
        let mut expected: Vec<_> = (1..=1_000)
            .flat_map(|item| {
                [BridgeEventKind::ItemStarted, BridgeEventKind::ContentDelta]
                    .map(|kind| (kind, Some(item)))
            })
            .collect();
        expected.push((BridgeEventKind::AgentChanged, None));
        expected.push((BridgeEventKind::ItemStarted, Some(1_001)));
        assert_eq!(delivered, expected);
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

struct Told(i64, std::sync::mpsc::Sender<(i64, bool)>);

impl Drop for Told {
    fn drop(&mut self) {
        let _ = self.1.send((self.0, false));
    }
}

#[test]
fn a_reading_goes_on_until_its_stop_or_a_later_one_whichever_comes_first() {
    let readings = Readings::default();
    let (told, said) = std::sync::mpsc::channel();
    let next = || said.recv_timeout(Duration::from_secs(10)).unwrap();
    let start = |number| {
        let (news, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let told = Told(number, told.clone());
        readings.start(number, async move {
            let told = told;
            while heard.recv().await.is_some() {
                let _ = told.1.send((told.0, true));
            }
        });
        move || {
            let _ = news.send(());
            next()
        }
    };
    let first = start(1);
    let second = start(2);
    assert_eq!((second(), first()), ((2, true), (1, true)));
    readings.stop(1);
    assert_eq!((next(), second()), ((1, false), (2, true)));
    readings.stop(4);
    assert_eq!(next(), (2, false));
    readings.stop(3);
    for late in [4, 3] {
        assert_eq!(start(late)(), (late, false));
    }
    let last = start(5);
    assert_eq!(last(), (5, true));
    drop(readings);
    assert_eq!(next(), (5, false));
}

#[test]
fn a_list_waits_for_a_lost_connection_and_tells_a_real_failure_once() {
    let mut answers = vec!["No such command.", "Meta-Harness is not running."];
    let mut open = || std::future::ready(Err(answers.pop().unwrap().to_owned()));
    let mut told = Vec::new();
    paused_runtime().block_on(async {
        let opened = connected(&mut open).await;
        let tell = |item| {
            told.push(item);
            true
        };
        follow_list::<(), _>(opened, open, tell).await;
    });
    assert_eq!(told, [Err("No such command.".to_owned())]);
}
