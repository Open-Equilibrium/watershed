use liquid_core::{Mutation, PageId};

use super::space::{Space, all_of, mutation, query};
use crate::api::history::BridgeActorKind;
use crate::api::workspace::{BridgeFound, BridgeResource, BridgeResourceKind};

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
