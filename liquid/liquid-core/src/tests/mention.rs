use super::{Flaky, new_page};
use crate::{Actor, Assignee, Mentioned, NamedAgent, PersonId, StartState, Store, Workspace};

fn named(name: &str) -> Mentioned {
    Mentioned {
        host: "desk".into(),
        host_name: "This Mac".into(),
        agent: NamedAgent {
            id: name.to_lowercase(),
            name: name.into(),
        },
    }
}

#[test]
fn a_comment_and_the_agents_it_names_are_saved_together_or_not_at_all() {
    let owner = Actor::Person(PersonId::new("benni"));
    let to = ["Builder", "Reviewer"].map(named);
    let mut whole = false;
    for writes in 0..12 {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        w.store.writes_left = Some(writes);
        let saved = w
            .mention(&owner, &page, "@Builder fix it, @Reviewer look", None, &to)
            .is_ok();
        whole = saved && w.store.writes_left.take() != Some(0);
        w.store.writes_left = None;
        w.docs.clear();
        assert_eq!(w.comments(&page).unwrap().len(), usize::from(saved));
        let starts = w.starts().unwrap();
        let mut asked: Vec<Assignee> = starts.iter().map(|start| start.to.to.clone()).collect();
        asked.sort_by_key(|to| format!("{to:?}"));
        let meant = to.each_ref().map(|to| Assignee::Agent(to.agent.clone()));
        let meant: &[Assignee] = if saved { &meant } else { &[] };
        assert_eq!(asked, meant, "after {writes} writes");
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
    let to = [named("Builder")];
    w.mention(&owner, &page, "@Builder fix it", None, &to)
        .unwrap();
    let start = w.starts().unwrap().remove(0).id;
    w.docs.clear();
    w.store.unreadable = Some(crate::Document::Comments(page));
    assert!(w.start_order(&start, None).is_err());
    w.store.unreadable = None;
    let order = w.start_order(&start, None).unwrap().unwrap();
    assert_eq!(order.stale, None);
    assert!(
        w.store
            .kept_under(crate::KeptKind::Assigned, "")
            .unwrap()
            .is_empty()
    );
}
