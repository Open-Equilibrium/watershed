use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use liquid_core::{Document, Error, PageId, Store, Write};

use super::database::first_field;
use super::space::{Space, written};
use super::workspace::typed;
use crate::api::database::BridgeCellKind;
use crate::replica_store::Replica;
use crate::state::locked;
use crate::tidy::{Stop, TidyPace, run, start_with, tidy};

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
    let stopped = tidy(&shared, || {
        assert!(space.inner.try_lock().is_ok(), "free between two steps");
        false
    });
    assert_eq!(stopped, Err(Stop::Woken));
    assert_eq!(loose(), 0, "the Page is packed, its Actions wait");
    assert_eq!(space.text(&space.block), text);
    assert_eq!(tidy(&shared, || true), Ok(()));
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
    assert_eq!(
        begun.recv_timeout(most),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
    );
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
fn an_unfinished_file_wakes_tidying_even_without_an_edit() {
    let space = Space::new("tidy-upload");
    let (waker, woken) = channel();
    locked(&space.inner).tidy = Some(waker);
    let bytes = vec![1; liquid_core::PART];
    for cancel in [true, false] {
        let added =
            space
                .door()
                .upload_with("file", bytes.len() as u64 + 1, &mut &bytes[..], |_| !cancel);
        assert_eq!(added.is_ok(), cancel);
        assert!(woken.try_recv().is_ok());
    }
}

#[test]
fn tidying_reports_storage_failures() {
    let millis = Duration::from_millis;
    let pace = TidyPace {
        quiet: millis(10),
        busy: millis(10),
        longest: millis(40),
    };
    let (waker, woken) = channel();
    waker.send(()).unwrap();
    let mut failure = Some(Stop::Failed(Error::Storage("disk full".into())));
    let mut told = Vec::new();
    let failing = || Err(failure.take().unwrap_or(Stop::Closed));
    run(&woken, &pace, failing, |error| told.push(error));
    assert!(told.contains(&Error::Storage("disk full".into())));
}
