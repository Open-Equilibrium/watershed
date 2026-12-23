use super::{Flaky, new_page};
use crate::{Actor, Mentioned, NamedAgent, PersonId, StartState, Store, Workspace};

#[test]
fn a_comment_and_the_agents_it_names_are_saved_together_or_not_at_all() {
    let owner = Actor::Person(PersonId::new("benni"));
    let builder = Mentioned {
        host: "desk".into(),
        host_name: "This Mac".into(),
        agent: NamedAgent {
            id: "builder".into(),
            name: "Builder".into(),
        },
    };
    let mut whole = false;
    for writes in 0..9 {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let to = std::slice::from_ref(&builder);
        w.store.writes_left = Some(writes);
        let saved = w
            .mention(&owner, &page, "@Builder fix it", None, to)
            .is_ok();
        whole = saved && w.store.writes_left.take() != Some(0);
        w.store.writes_left = None;
        w.docs.clear();
        assert_eq!(w.comments(&page).unwrap().len(), usize::from(saved));
        let starts = w.starts().unwrap();
        assert_eq!(starts.len(), usize::from(saved), "after {writes} writes");
        assert!(starts.iter().all(|start| start.state == StartState::Ready));
        if !saved {
            w.mention(&owner, &page, "Nobody is asked", None, &[])
                .unwrap();
            assert!(w.starts().unwrap().is_empty());
        }
        if whole {
            break;
        }
    }
    assert!(whole);
}

#[test]
fn an_order_that_cannot_be_read_never_counts_as_a_deleted_comment() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let to = [Mentioned {
        host: "desk".into(),
        host_name: "This Mac".into(),
        agent: NamedAgent {
            id: "builder".into(),
            name: "Builder".into(),
        },
    }];
    w.mention(&owner, &page, "@Builder fix it", None, &to)
        .unwrap();
    let start = w.starts().unwrap().remove(0).id;
    w.docs.clear();
    w.store.unreadable = Some(crate::Document::Comments(page));
    assert!(w.start_order(&start).is_err());
    w.store.unreadable = None;
    let order = w.start_order(&start).unwrap().unwrap();
    assert_eq!(order.stale, None);
    assert!(
        w.store
            .kept_under(crate::KeptKind::Assigned, "")
            .unwrap()
            .is_empty()
    );
}
