use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use liquid_core::{Document, Error, PageId, Store as _, Write};

use super::space::Space;
use super::workspace::typed;
use crate::replica_store::Replica;
use crate::state::locked;
use crate::tidy::{Pace, Stop, run, start_with, tidy};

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
}

#[test]
fn a_workspace_that_closes_ends_its_tidying() {
    let (_folder, workspace) = super::workspace::open("tidy-ends");
    let shared = Arc::downgrade(&workspace.inner);
    drop(workspace);
    assert!(
        shared.upgrade().is_none(),
        "nothing holds a closed Workspace"
    );
    assert_eq!(tidy(&shared, || true), Err(Stop::Closed));
}

#[test]
fn closing_a_workspace_does_not_wait_for_a_document_being_packed() {
    let space = Space::new("tidy-held-open");
    for at in 0..900 {
        space.make(typed(&space.page, &space.block, 1 + at % 9, "x"));
    }
    let (packing, begun) = channel();
    let (release, held) = channel::<()>();
    let pace = Pace {
        quiet: Duration::from_millis(1),
        longest: Duration::from_millis(1),
    };
    let between = move || {
        packing.send(()).unwrap();
        held.recv().ok();
    };
    start_with(&space.inner, pace, between).unwrap();
    let most = Duration::from_secs(30);
    begun.recv_timeout(most).expect("it packs");
    let (closed, closes) = channel();
    std::thread::spawn(move || {
        drop(space);
        closed.send(()).unwrap();
    });
    closes.recv_timeout(most).expect("closing waits for it");
    drop(release);
    let steps = std::iter::from_fn(|| begun.recv_timeout(most).ok()).count();
    assert_eq!(steps, 0, "it stops at the next step");
}

#[test]
fn tidying_that_fails_is_tried_again_ever_later_and_told_once() {
    let millis = Duration::from_millis;
    let pace = Pace {
        quiet: millis(10),
        longest: millis(40),
    };
    let (waker, woken) = channel();
    waker.send(()).unwrap();
    let mut waker = Some(waker);
    let mut tries = Vec::new();
    let mut told = Vec::new();
    let full = || Err(Stop::Failed(Error::Storage("disk full".into())));
    let tidy = || {
        tries.push(Instant::now());
        match tries.len() {
            5 => {
                waker.as_ref().unwrap().send(()).unwrap();
                Ok(())
            }
            7 => {
                waker = None;
                full()
            }
            _ => full(),
        }
    };
    run(&woken, &pace, tidy, |error| told.push(error));
    assert_eq!(tries.len(), 7, "a closed Workspace ends it");
    assert_eq!(told, vec![Error::Storage("disk full".into()); 2]);
    let waits: Vec<Duration> = tries.windows(2).map(|two| two[1] - two[0]).collect();
    let least = [20, 40, 40, 40, 10, 20].map(millis);
    assert!(
        waits.iter().zip(least).all(|(wait, least)| *wait >= least),
        "{waits:?}"
    );
}

#[test]
fn a_document_that_cannot_be_packed_is_told_and_stops_nothing_else() {
    let space = Space::new("unpackable");
    for at in 0..900 {
        space.make(typed(&space.page, &space.block, 1 + at % 9, "x"));
    }
    let broken = Document::Page(PageId::new().unwrap());
    let chunks = (0..60).map(|_| Write::Append {
        document: broken.clone(),
        chunk: b"broken".to_vec(),
    });
    let chunks: Vec<Write> = chunks.collect();
    let swap = |store| locked(&space.inner).workspace.replace_store(store);
    let mut store = swap(Replica::Closed);
    store.migrate(&chunks).unwrap();
    let shared = Arc::downgrade(&space.inner);
    assert!(matches!(tidy(&shared, || true), Err(Stop::Failed(_))));
    swap(store);
    assert!(matches!(tidy(&shared, || true), Err(Stop::Failed(_))));
    let left = space.with_core(|core| {
        let loose = core.loose_documents().unwrap();
        (loose, core.tidy_store().unwrap())
    });
    assert_eq!(left, Ok((vec![broken], false)));
}
