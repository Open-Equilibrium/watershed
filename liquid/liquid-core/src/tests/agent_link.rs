use super::{Flaky, Store};
use crate::{HeldLink, KeptKind, PersonId, Workspace};

fn held() -> HeldLink {
    HeldLink {
        address: "wss://build".into(),
        link: "link".into(),
    }
}

#[test]
fn this_computer_is_known_whole_or_as_before() {
    let mut whole = false;
    for writes in 0..9 {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        w.local_host("before").unwrap();
        assert!(
            w.link_host("now", &held(), "Build server", Some("/bin/liq"))
                .unwrap()
        );
        let kept = |w: &mut Workspace<Flaky>| {
            let kept = w.store.inner.kept_under(KeptKind::Link, "");
            kept.unwrap()
        };
        let before = kept(&mut w);
        w.store.writes_left = Some(writes);
        whole = w.local_host("now").is_ok();
        w.store.writes_left = None;
        if whole {
            assert_eq!(kept(&mut w).len(), 1);
            break;
        }
        assert_eq!(kept(&mut w), before, "after {writes} writes");
        w.local_host("now").unwrap();
        assert!(
            !w.link_host("now", &held(), "Build server", Some("/bin/liq"))
                .unwrap()
        );
    }
    assert!(whole);
}
