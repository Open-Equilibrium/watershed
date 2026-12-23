use std::sync::Arc;

use super::space::Space;
use super::workspace::typed;
use crate::tidy::{Tidied, tidy};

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
    let mut steps = 0;
    let stopped = tidy(&shared, || {
        steps += 1;
        assert!(space.inner.try_lock().is_ok(), "free between two steps");
        false
    });
    assert_eq!((stopped, steps), (Tidied::Woken, 1));
    assert_eq!(space.text(&space.block), text);
    assert_eq!(tidy(&shared, || true), Tidied::Done);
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
    assert_eq!(tidy(&shared, || true), Tidied::Done);
}
