use liquid_core::{Mutation, PageId};

use super::space::{Space, all_of, mutation, query};
use crate::api::automation::{BridgeNamedAgent, BridgeStartState};
use crate::api::comment::BridgeKnownAgents;
use crate::api::history::BridgeActorKind;
use crate::api::workspace::{BridgeFound, BridgeResource, BridgeResourceKind};
use crate::threads;

#[test]
fn the_comments_of_a_row_reach_its_page_its_card_and_the_search() {
    let space = Space::new("comments");
    let table = space.table("Tickets");
    let row = space.row(&table);
    let place = space.find(query!(RowPage, block = &table, row = &row));
    let page = place.row_page.unwrap().page;
    let on_page = BridgeResource {
        page: Some(page.clone()),
        ..all_of(BridgeResourceKind::Comments)
    };
    let of_table = BridgeResource {
        block: Some(table.clone()),
        ..all_of(BridgeResourceKind::Table)
    };
    let heard = [space.hear(1, on_page), space.hear(2, of_table)];
    let before = heard.each_ref().map(|heard| heard.lock().unwrap().len());

    let ask = mutation!(AddComment, page = &page, text = "Which zebra?");
    let asked = space.make(ask).comment.unwrap();
    space.as_scribe(Mutation::AddComment {
        page: PageId::parse(&page).unwrap(),
        text: "The striped one.".into(),
        answers: liquid_core::CommentId::parse(&asked),
        id: None,
    });
    let after = heard.each_ref().map(|heard| heard.lock().unwrap().len());
    assert_eq!(after, before.map(|count| count + 1));

    let listed = space.find(query!(Comments, page = &page)).comments.unwrap();
    assert_eq!((listed.open, listed.resolved), (2, 0));
    let answer = &listed.comments[1];
    assert_eq!(answer.answers.as_deref(), Some(asked.as_str()));
    assert_eq!(answer.author.kind, BridgeActorKind::Agent);
    assert!(answer.thread.is_some() && answer.host.is_some());
    assert_eq!(listed.comments[0].thread, None);
    let on_card = || space.find(query!(Rows, block = &table)).rows[0].comments;
    assert_eq!(on_card(), 2);
    let hit = || space.find(query!(Search, search = "zebra")).hits.remove(0);
    let found = hit();
    assert_eq!((found.found, &found.id), (BridgeFound::Comment, &asked));
    assert_eq!(found.author.unwrap().kind, BridgeActorKind::Person);
    assert_eq!(found.row_page.unwrap().row, row);

    let edit = mutation!(
        EditComment,
        page = &page,
        comment = &asked,
        text = "Which zebra now?"
    );
    space.make(edit);
    let resolve = mutation!(ResolveComment, page = &page, comment = &asked, on = true);
    space.make(resolve);
    assert_eq!(on_card(), 0);
    assert_eq!(
        (hit().id, hit().text),
        (asked.clone(), "Which zebra now?".into())
    );
    let first = query!(Comments, page = &page, limit = 1);
    let first = space.find(first).comments.unwrap();
    assert_eq!(
        (first.open, first.resolved, first.comments.len()),
        (0, 1, 1)
    );
    assert!(first.comments[0].edited);
    space.make(mutation!(DeleteComment, page = &page, comment = &asked));
    let none = space.find(query!(Comments, page = &page)).comments.unwrap();
    assert!(none.comments.is_empty());
}

#[test]
fn an_agent_named_in_a_comment_is_asked_only_on_this_computer() {
    let space = Space::new("mentions");
    let table = space.table("Tickets");
    let row = space.row(&table);
    let place = space.find(query!(RowPage, block = &table, row = &row));
    let page = place.row_page.unwrap().page;
    let on_page = BridgeResource {
        page: Some(page.clone()),
        ..all_of(BridgeResourceKind::Comments)
    };
    threads::set_host("desk".into());
    let of = |host: &str| BridgeKnownAgents {
        host: host.into(),
        host_name: "This Mac".into(),
        agents: vec![BridgeNamedAgent {
            id: "builder".into(),
            name: "Builder".into(),
        }],
    };
    let ask = || {
        let text = "@Builder which zebra?".to_owned();
        space.mention(page.clone(), text, None, None).unwrap()
    };
    let refused = space.know_agents(of("studio")).unwrap_err();
    assert!(refused.contains("this computer"));
    assert_eq!(space.known_agents().unwrap(), None);
    let unknown = ask().comment.unwrap();
    assert!(space.starts().unwrap().is_empty());
    space.make(mutation!(DeleteComment, page = &page, comment = &unknown));
    space.know_agents(of("desk")).unwrap();
    assert_eq!(space.known_agents().unwrap(), Some(of("desk")));
    let asked = ask().comment.unwrap();
    let start = space.starts().unwrap().remove(0);
    assert_eq!((start.state, &start.row), (BridgeStartState::Ready, &None));
    let on = start.comment.as_ref().unwrap();
    assert_eq!((&on.page, &on.comment), (&page, &asked));

    let starts = space.hear(1, all_of(BridgeResourceKind::Starts));
    let comments = space.hear(2, on_page);
    let heard = || (starts.lock().unwrap().len(), comments.lock().unwrap().len());
    space
        .send_starts(vec![start.id.clone()], "t1".into(), None, None)
        .unwrap();
    let before = heard();
    assert_eq!(space.accept_mention(start.id.clone()), Ok(true));
    assert_eq!(heard(), (before.0 + 1, before.1 + 1));
    assert_eq!(space.accept_mention(start.id.clone()), Ok(false));
    let listed = space.find(query!(Comments, page = &page)).comments.unwrap();
    assert_eq!((listed.open, listed.comments.len()), (1, 1));
    let worker = &listed.comments[0].asked[0];
    assert_eq!(
        (&worker.assignment, worker.thread.as_str()),
        (&start.id, "t1")
    );
}
