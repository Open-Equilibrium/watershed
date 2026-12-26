use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{
    Actor, BlockId, Cell, Created, Document, Error, Mutation, Origin, PageId, Request, Store as _,
    Workspace, Write,
};

use super::space::Space;
use super::workspace::typed;
use crate::replica_store::Replica;
use crate::state::{Inner, locked};
use crate::tidy::{Pace, Stop, run, start_with, tidy};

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
fn a_big_table_with_many_edits_leaves_and_is_then_packed() {
    let space = Space::new("tidy-leaves");
    let table = BlockId::parse(&space.table("Costs")).unwrap();
    let document = Document::Table(table.clone());
    let apply = |core: &mut Workspace<Replica>, mutation| {
        let request = Request {
            actor: Actor::Person(core.owner().clone()),
            origin: Origin::Ui,
            mutation,
        };
        core.apply(request).unwrap().created
    };
    let (row, field) = space
        .with_core(|core| {
            let field = core.database(&table).unwrap().unwrap().fields[0].id.clone();
            let next = |at: &u64| Some(at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1));
            let noise = std::iter::successors(Some(1), next).map(|at| 33 + (at >> 33) as u8 % 90);
            let long: String = noise.take(1_500_000).map(char::from).collect();
            let rows = vec![vec![(field.clone(), Cell::Text(long))], vec![]];
            let block = table.clone();
            match apply(core, Mutation::AddRows { block, rows }) {
                Some(Created::Rows(rows)) => (rows[1].clone(), field),
                _ => panic!("rows"),
            }
        })
        .unwrap();
    let with_store = |step: &dyn Fn(&mut Replica) -> usize| {
        let mut inner = locked(&space.inner);
        let mut store = inner.workspace.replace_store(Replica::Closed);
        let chunks = step(&mut store);
        inner.workspace.replace_store(store);
        chunks
    };
    let stored = |store: &mut Replica| store.chunks(&document).unwrap().len();
    let whole = |store: &mut Replica| {
        let snapshot = store.chunks(&document).unwrap().concat();
        let document = document.clone();
        store
            .migrate(&[Write::Replace { document, snapshot }])
            .unwrap();
        stored(store)
    };
    assert_eq!(with_store(&whole), 1);
    let edit = |core: &mut Workspace<Replica>| {
        for at in 0..501 {
            let set = Mutation::SetCell {
                block: table.clone(),
                row: row.clone(),
                field: field.clone(),
                value: Cell::Text(format!("Draft {at}")),
            };
            apply(core, set);
        }
    };
    space.with_core(edit).unwrap();
    tidy(&Arc::downgrade(&space.inner), || true).unwrap();
    assert_eq!(with_store(&stored), 502, "it has not grown by a quarter");

    space.rest_last_table(Duration::from_secs(1));
    space
        .with_core(|core| core.database(&table).unwrap())
        .unwrap();
    let pace = Pace {
        quiet: Duration::from_millis(1),
        busy: Duration::from_secs(60),
        longest: Duration::from_millis(1),
    };
    start_with(&space.inner, pace, || ()).unwrap();
    crate::typing::start(&space.inner).unwrap();
    locked(&space.inner).release_unfollowed();
    let begun = Instant::now();
    while space.is_table_loaded(&table) {
        assert!(begun.elapsed().as_secs() < 90, "the Table never leaves");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(begun.elapsed().as_millis() >= 990, "it stays for a while");
    while with_store(&stored) > 1 {
        assert!(begun.elapsed().as_secs() < 90, "it is never packed");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!space.is_table_loaded(&table), "packed without the Table");
}

#[test]
fn tidying_waits_for_a_pause_but_not_forever() {
    let millis = Duration::from_millis;
    let pace = Pace {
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
fn tidying_that_fails_is_tried_again_ever_later_and_told_once() {
    let millis = Duration::from_millis;
    let pace = Pace {
        quiet: millis(10),
        busy: millis(10),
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
