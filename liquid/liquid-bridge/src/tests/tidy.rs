use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{Document, Error, PageId, Store, Write};

use super::database::first_field;
use super::space::{Space, written};
use super::workspace::typed;
use crate::api::database::BridgeCellKind;
use crate::replica_store::Replica;
use crate::state::{Inner, locked};

pub(super) fn end_tidying(inner: &Arc<Mutex<Inner>>) {
    let held = Arc::weak_count(inner);
    let waker = locked(inner).tidy.take();
    drop(waker.expect("tidying runs"));
    let begun = Instant::now();
    while Arc::weak_count(inner) == held {
        assert!(begun.elapsed().as_secs() < 10, "tidying goes on");
        std::thread::sleep(Duration::from_millis(1));
    }
}
use crate::tidy::{TidyPace, Stop, run, start_with, tidy};

#[test]
fn typed_text_is_packed_step_by_step_and_a_stop_loses_nothing() {
    let space = Space::new("tidied");
    for at in 0..900 {
        space.make(typed(&space.page, &space.block, 1 + at % 9, "x"));
    }
    let text = space.text(&space.block);
    let history = || {
        space
            .with_core(|core| core.history(None, 2_000).unwrap())
            .unwrap()
    };
    let before = history();
    let shared = Arc::downgrade(&space.inner);
    let loose = || {
        space
            .with_core(|core| core.loose_documents().unwrap().len())
            .unwrap()
    };
    assert_eq!(loose(), 1);
    let mut steps = 0;
    let stopped = tidy(&shared, || {
        steps += 1;
        assert!(space.inner.try_lock().is_ok(), "free between two steps");
        false
    });
    assert_eq!((stopped, steps), (Err(Stop::Woken), 1));
    assert_eq!(loose(), 0, "the Page is packed, its Actions wait");
    assert_eq!(space.text(&space.block), text);
    let mut steps = 0;
    let done = tidy(&shared, || {
        steps += 1;
        true
    });
    assert_eq!((done, steps >= 2), (Ok(()), true), "{steps} steps");
    let left = space.with_core(|core| core.tidy_store().unwrap());
    assert_eq!(left, Ok(false), "nothing is left to pack");
    assert_eq!(space.text(&space.block), text);
    assert_eq!(history(), before);
    space.make(typed(&space.page, &space.block, 1, "y"));
    assert_eq!(history()[1..], before[..]);

    let broken = Document::Page(PageId::new().unwrap());
    let chunk = || Write::Append {
        document: broken.clone(),
        chunk: b"broken".to_vec(),
    };
    let chunks: Vec<Write> = (0..60).map(|_| chunk()).collect();
    let mut store = locked(&space.inner)
        .workspace
        .replace_store(Replica::Closed);
    store.migrate(&chunks).unwrap();
    locked(&space.inner).workspace.replace_store(store);
    let failed = tidy(&shared, || true);
    assert!(matches!(failed, Err(Stop::Failed(_))), "{failed:?}");
    drop(space);
    assert_eq!(tidy(&shared, || true), Err(Stop::Closed));
}

#[test]
fn tidying_waits_for_a_pause_but_not_forever() {
    let millis = Duration::from_millis;
    let pace = TidyPace {
        quiet: millis(400),
        busy: millis(800),
        longest: millis(400),
    };
    let (waker, woken) = channel();
    let begun = Instant::now();
    waker.send(()).unwrap();
    let busy = std::thread::spawn(move || {
        while waker.send(()).is_ok() {
            std::thread::sleep(millis(5));
        }
    });
    let mut tries = Vec::new();
    let tidy = || {
        tries.push(begun.elapsed());
        match tries.len() {
            1 => Err(Stop::Woken),
            2 => Ok(()),
            _ => Err(Stop::Closed),
        }
    };
    run(&woken, &pace, tidy, |_| ());
    drop(woken);
    busy.join().unwrap();
    assert_eq!(tries.len(), 3);
    for (at, tried) in tries.iter().enumerate() {
        assert!(*tried >= millis(800) * (at as u32 + 1), "{tries:?}");
    }
}

#[test]
fn a_workspace_that_closes_stops_the_packing_of_a_document() {
    let space = Space::new("tidy-held-open");
    for at in 0..900 {
        space.make(typed(&space.page, &space.block, 1 + at % 9, "x"));
    }
    let (packing, begun) = channel();
    let (release, held) = channel::<()>();
    let pace = TidyPace {
        quiet: Duration::from_millis(1),
        busy: Duration::from_secs(60),
        longest: Duration::from_millis(1),
    };
    let between = move || {
        packing.send(()).unwrap();
        let _ = held.recv();
    };
    start_with(&space.inner, pace, between).unwrap();
    let most = Duration::from_secs(30);
    begun.recv_timeout(most).expect("it packs");
    drop(space);
    drop(release);
    let steps = std::iter::from_fn(|| begun.recv_timeout(most).ok()).count();
    assert_eq!(steps, 0, "it stops at the next step");
}

#[test]
fn a_document_that_leaves_memory_wakes_tidying() {
    let space = Space::new("tidy-leaves");
    let table = space.table("Costs");
    let field = first_field(&space, &table);
    let next = |at: &u64| Some(at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1));
    let noise = std::iter::successors(Some(1), next).map(|at| 33 + (at >> 33) as u8 % 90);
    let long: String = noise.take(1_500_000).map(char::from).collect();
    let (whole, row) = (space.row(&table), space.row(&table));
    let text = |text: &str| written(BridgeCellKind::Text, text);
    space.fill(&table, &whole, &field, text(&long));
    for at in 0..501 {
        space.fill(&table, &row, &field, text(&format!("Draft {at}")));
    }
    let (waker, woken) = channel();
    locked(&space.inner).tidy = Some(waker);
    space.rest_nothing();
    locked(&space.inner).release_unfollowed();
    assert!(woken.try_recv().is_ok());
}

#[test]
fn tidying_that_fails_waits_longer_each_time_and_is_told_once() {
    let millis = Duration::from_millis;
    let pace = TidyPace {
        quiet: millis(10),
        busy: millis(10),
        longest: millis(40),
    };
    let (waker, woken) = channel();
    waker.send(()).unwrap();
    let mut tries = Vec::new();
    let mut told = Vec::new();
    let failing = || {
        tries.push(Instant::now());
        match tries.len() {
            3 => Err(Stop::Closed),
            _ => Err(Stop::Failed(Error::Storage("disk full".into()))),
        }
    };
    run(&woken, &pace, failing, |error| told.push(error));
    assert_eq!(told, [Error::Storage("disk full".into())]);
    assert!(tries[1] - tries[0] >= millis(20));
    assert!(tries[2] - tries[1] >= millis(40));
}
