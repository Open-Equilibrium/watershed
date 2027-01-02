use std::slice;

use liquid_channel::{HITS_PER_ROUND, MAX_SEARCHED_HITS};
use serde_json::{Value, json};

use super::changes::{create_page, create_table, moved_rows, new_row, table_block};
use super::{Flaky, add_text, agrees, apply, created, started};
use crate::{
    Actor, AgentProfileId, Allows, BlockId, Cell, Created, Document, Grant, Mutation, PageId,
    PageSearch, RoleId, RoleSetup, Target, Workspace,
};

struct Shop {
    w: Workspace<Flaky>,
    shown: BlockId,
    shown_page: PageId,
    hidden: BlockId,
    hidden_page: PageId,
    role: RoleId,
    actor: Actor,
}

impl Shop {
    fn new() -> Self {
        let (mut w, area, _) = started::<Flaky>();
        let [(shown, shown_page), (hidden, hidden_page)] = ["Open", "Secret"].map(|name| {
            let table = id_of!(Table, created(&mut w, create_table(&area, name)));
            let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
            let row = new_row(&table, vec![(title, Cell::Text(format!("{name} row")))]);
            let row = id_of!(Row, created(&mut w, row));
            let page = w.row_page(&table, &row).unwrap();
            add_text(&mut w, &page, None, "The budget of the year.");
            (table, page)
        });
        let read = Grant {
            target: Target::Table(shown.clone()),
            allows: Allows {
                read: true,
                ..Allows::default()
            },
        };
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants: vec![read],
            sensitive: Vec::new(),
        };
        let role = id_of!(Role, created(&mut w, Mutation::CreateRole { setup }));
        let profile = AgentProfileId::new("scribe");
        let set = Mutation::SetAgentRole {
            agent: profile.clone(),
            role: role.clone(),
        };
        apply(&mut w, set).unwrap();
        let allow = Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
            profile: profile.clone(),
            role: role.clone(),
            area: None,
            expires: None,
        };
        apply(&mut w, allow).unwrap();
        let actor = w
            .agent_actor("desk", "t", Some(&profile), &mut Vec::new())
            .unwrap();
        Self {
            w,
            shown,
            shown_page,
            hidden,
            hidden_page,
            role,
            actor,
        }
    }

    fn reopened(self, change: impl FnOnce(&mut Flaky)) -> Self {
        let mut store = self.w.into_store();
        change(&mut store);
        Self {
            w: Workspace::open(store).unwrap(),
            ..self
        }
    }

    fn crowded(self, many: usize, table: fn(&Self) -> &BlockId) -> Self {
        let crowd = Some((many, table(&self).clone()));
        self.reopened(|store| store.crowd = crowd)
    }

    fn begun(&mut self, args: Value) -> PageSearch {
        self.w.page_search(&self.actor, &args).unwrap().unwrap()
    }

    fn found(&mut self, args: Value) -> Value {
        self.w.cli(self.actor.clone(), "pages", args).unwrap().0
    }

    fn withdraw(&mut self, mut search: PageSearch) {
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants: Vec::new(),
            sensitive: Vec::new(),
        };
        let role = self.role.clone();
        apply(&mut self.w, Mutation::SetRole { role, setup }).unwrap();
        let now = self.found(json!({"search": "budget"}));
        assert_eq!(now, json!({"pages": []}));
        let found = loop {
            if let Some(found) = self.w.search_on(&mut search).unwrap() {
                break found;
            }
        };
        assert_eq!(found, now);
    }
}

#[test]
fn a_search_never_loads_a_row_page_or_table_the_agent_may_not_read() {
    let mut shop = Shop::new();
    super::without_table_hint(&mut shop.w, &shop.shown_page);
    for hidden in [
        Document::Page(shop.hidden_page.clone()),
        Document::Table(shop.hidden.clone()),
    ] {
        shop = shop.reopened(|store| store.unreadable = Some(hidden));
        let found = shop.found(json!({"search": "budget"}));
        assert_eq!(found["pages"].as_array().unwrap().len(), 1);
        assert_eq!(found["pages"][0]["id"], shop.shown_page.as_str());
        assert_eq!(found["pages"][0]["table"], shop.shown.as_str());
        assert_eq!(found["pages"][0]["title"], "Open row");
        assert_eq!(found.get("cursor"), None);
        assert_eq!(found.get("complete"), None);
    }
}

#[test]
fn a_search_works_in_rounds_and_ends_when_the_grant_does() {
    let mut shop = Shop::new().crowded(2 * HITS_PER_ROUND, |shop| &shop.shown);
    let mut search = shop.begun(json!({"search": "budget"}));
    let mut rounds = 1;
    let found = loop {
        if let Some(found) = shop.w.search_on(&mut search).unwrap() {
            break found;
        }
        rounds += 1;
    };
    assert_eq!(found["pages"][0]["id"], shop.shown_page.as_str());
    assert!(rounds > 2, "{rounds}");

    let mut search = shop.begun(json!({"search": "budget"}));
    assert_eq!(shop.w.search_on(&mut search).unwrap(), None);
    let end = Mutation::RevokeAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
    };
    apply(&mut shop.w, end).unwrap();
    assert_eq!(shop.w.search_on(&mut search).unwrap_err().code, "no_grant");
}

#[test]
fn a_search_stops_at_its_bound_and_says_that_it_is_not_complete() {
    let mut shop = Shop::new().crowded(MAX_SEARCHED_HITS, |shop| &shop.shown);
    let found = shop.found(json!({"search": "budget"}));
    assert_eq!(found, json!({"pages": [], "complete": false}));

    let at = MAX_SEARCHED_HITS.to_string();
    let args = json!({"search": "budget", "cursor": at});
    let refused = shop.w.page_search(&shop.actor, &args);
    assert_eq!(refused.err().unwrap().code, "usage");
}

#[test]
fn a_right_that_ends_during_a_search_ends_its_hits() {
    let mut shop = Shop::new().crowded(2 * HITS_PER_ROUND, |shop| &shop.shown);
    let mut search = shop.begun(json!({"search": "budget"}));
    assert_eq!(shop.w.search_on(&mut search).unwrap(), None);
    shop.withdraw(search);
}

#[test]
fn hits_the_agent_may_not_read_never_cut_its_search_short() {
    let mut shop = Shop::new();
    let alone = shop.found(json!({"search": "nothing"}));
    let mut shop = shop.crowded(MAX_SEARCHED_HITS + 1, |shop| &shop.hidden);
    assert_eq!(shop.found(json!({"search": "nothing"})), alone);
}

#[test]
fn a_restored_table_skips_the_reverted_move_and_keeps_other_changes_reversible() {
    let (mut w, area, _) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let [(from, _), (to, on)] = ["Open", "Done"].map(|name| {
        let page = id_of!(Page, created(&mut w, create_page(&area, None, name)));
        match created(&mut w, table_block(&page, name)) {
            Created::Block { block, .. } => (block, page),
            other => panic!("{other:?}"),
        }
    });
    let row = id_of!(Row, created(&mut w, new_row(&from, Vec::new())));
    let page = w.row_page(&from, &row).unwrap();
    let moved = apply(&mut w, moved_rows(&from, vec![row], &to)).unwrap();
    let undone = w.revert(&owner, slice::from_ref(&moved.action)).unwrap();
    let other = id_of!(Row, created(&mut w, new_row(&to, Vec::new())));
    let crate::Restored::Asks(told) = w
        .restore_told(&owner, (&on, &moved.action), false, None)
        .unwrap()
    else {
        panic!()
    };
    assert!(!told.mark.is_empty());
    assert_eq!(
        told.left.unwrap().notices,
        ["Moved rows stay in their current Tables."]
    );
    let restored = w.restore(&owner, &on, &moved.action).unwrap();
    assert!(
        restored
            .left
            .notices
            .iter()
            .any(|line| line.contains("moved"))
    );
    assert!(w.rows(&to, &super::row_query()).unwrap().rows.is_empty());
    add_text(&mut w, &page, None, "The budget of last year.");
    let text = w.history(None, 1).unwrap().remove(0).id;
    add_text(&mut w, &page, None, "The budget of the year.");
    assert_eq!(w.row_of(&page).unwrap().unwrap().0, from);
    let turn = [undone.action, restored.action, text];
    w.revert(&owner, &turn).unwrap();
    assert_eq!(w.row_of(&page).unwrap().unwrap().0, to);
    assert!(w.row_page(&to, &other).is_ok());
    agrees(&mut w, "the revert");
}

#[test]
fn removing_a_moved_row_updates_links_to_its_first_table() {
    let (mut w, area, _) = started::<Flaky>();
    let [from, to] = ["Open", "Done"].map(|name| super::new_table(&mut w, &area, name));
    let title = w.first_field(&from).unwrap().unwrap();
    let row = id_of!(
        Row,
        created(
            &mut w,
            new_row(&from, vec![(title, Cell::Text("Fjord".into()))])
        )
    );
    let (orders, link) = super::linked_table(&mut w, &area, "Orders", &from);
    created(
        &mut w,
        new_row(&orders, vec![(link, Cell::Links(vec![row.clone()]))]),
    );
    let moved = id_of!(Rows, created(&mut w, moved_rows(&from, vec![row], &to)));
    assert_eq!(w.search("Fjord", crate::Found::Row, 9).unwrap().len(), 2);
    apply(&mut w, super::changes::remove_row(&to, &moved[0])).unwrap();
    agrees(&mut w, "removed after moving");
    let owner = Actor::Person(w.owner().clone());
    w.undo(&owner).unwrap().unwrap();
    agrees(&mut w, "undo removal");
    w.redo(&owner).unwrap().unwrap();
    agrees(&mut w, "redo removal");
}

#[test]
fn a_restored_destination_never_shares_the_page_even_after_another_move() {
    for change in ["back", "onward", "remove", "origin", "comment"] {
        let (mut w, area, target) = started::<Flaky>();
        let owner = Actor::Person(w.owner().clone());
        let from = super::new_table(&mut w, &area, "Open");
        let on = id_of!(Page, created(&mut w, create_page(&area, None, "Done")));
        let Created::Block { block: to, .. } = created(&mut w, table_block(&on, "Done")) else {
            panic!()
        };
        let title = w.first_field(&from).unwrap().unwrap();
        let row = id_of!(
            Row,
            created(
                &mut w,
                new_row(&from, vec![(title, Cell::Text("Fjord".into()))])
            )
        );
        let page = w.row_page(&from, &row).unwrap();
        if matches!(change, "onward" | "remove" | "origin") {
            add_text(&mut w, &page, None, "Budget");
        }
        let moved = apply(&mut w, moved_rows(&from, vec![row.clone()], &to)).unwrap();
        let Some(Created::Rows(rows)) = moved.created else {
            panic!()
        };
        w.revert(&owner, slice::from_ref(&moved.action)).unwrap();
        assert_eq!(
            w.restore(&owner, &on, &moved.action),
            Err(crate::Error::NoChange)
        );
        assert_eq!(w.row_page(&from, &row).unwrap(), page);
        assert!(matches!(
            w.row_page(&to, &rows[0]),
            Err(crate::Error::NotFound)
        ));
        let rows = if change == "origin" {
            rows
        } else {
            let again = moved_rows(&from, vec![row.clone()], &to);
            let rows = id_of!(Rows, created(&mut w, again));
            assert_eq!(
                w.restore(&owner, &on, &moved.action),
                Err(crate::Error::NoChange)
            );
            assert_eq!(w.rows(&to, &super::row_query()).unwrap().rows.len(), 1);
            rows
        };
        match change {
            "back" => {
                add_text(&mut w, &page, None, "Budget");
                apply(&mut w, moved_rows(&to, rows, &from)).unwrap();
                agrees(&mut w, "back");
                add_text(&mut w, &page, None, "Next year");
            }
            "origin" => {
                let text = apply(&mut w, super::changes::new_section(&page, "Later")).unwrap();
                let undo = w.revert(&owner, &[text.action]).unwrap();
                let other = super::new_table(&mut w, &area, "Other");
                w = Workspace::open(w.into_store()).unwrap();
                w.store.unreadable = Some(Document::Table(other));
                apply(&mut w, super::changes::remove_row(&from, &row)).unwrap();
                w.store.unreadable = None;
                agrees(&mut w, "origin removed");
                w.revert(&owner, &[undo.action]).unwrap();
            }
            "onward" => {
                let next = super::new_table(&mut w, &area, "Next");
                apply(&mut w, moved_rows(&to, rows, &next)).unwrap();
            }
            _ => {
                if change == "comment" {
                    let add = Mutation::AddComment {
                        page,
                        text: format!("Budget [link](liquid://page/{target})"),
                        id: None,
                        answers: None,
                    };
                    apply(&mut w, add).unwrap();
                }
                apply(&mut w, Mutation::RemoveRows { block: to, rows }).unwrap();
            }
        }
        agrees(&mut w, change);
    }
}

#[test]
fn opening_an_old_index_drops_rows_that_no_longer_exist() {
    use crate::{Found, IndexEntry, IndexWrite, Store};
    let (w, _, _) = started::<Flaky>();
    let mut store = w.into_store();
    let stale = IndexWrite {
        found: Found::Row,
        id: "old/row".into(),
        entry: Some(IndexEntry {
            page: None,
            table: None,
            text: "Fjord".into(),
        }),
    };
    store.index(&[stale], Some(12)).unwrap();
    let mut w = Workspace::open(store).unwrap();
    assert!(w.search("Fjord", Found::Row, 9).unwrap().is_empty());
}

#[test]
fn a_role_change_applies_to_the_whole_search_answer() {
    let mut shop = Shop::new();
    for _ in 0..24 {
        let row = id_of!(Row, created(&mut shop.w, new_row(&shop.shown, Vec::new())));
        let page = shop.w.row_page(&shop.shown, &row).unwrap();
        add_text(&mut shop.w, &page, None, "Budget");
    }
    let (_, page) = super::new_page(&mut shop.w);
    let (block, _) = add_text(&mut shop.w, &page, None, "Draft");
    let mut typing = shop.begun(json!({"search": "budget"}));
    let mut at = 1;
    loop {
        if let Some(answer) = shop.w.search_on(&mut typing).unwrap() {
            assert_eq!(answer["pages"].as_array().unwrap().len(), 25);
            assert_eq!(answer.get("cursor"), None);
            break;
        }
        let edit = super::changes::letters(at, 0, "x");
        let request = super::typing::typed_on((page.clone(), block.clone()), edit);
        shop.w.type_into(request).unwrap();
        shop.w.finish_typing().unwrap();
        at += 1;
    }
    let reads = shop.w.store.texts_read;
    let mut search = shop.begun(json!({"search": "budget"}));
    while shop.w.store.texts_read == reads {
        assert_eq!(shop.w.search_on(&mut search).unwrap(), None);
    }
    shop.withdraw(search);
}

#[test]
fn removing_an_unmoved_row_needs_no_unrelated_table() {
    let (mut w, area, _) = started::<Flaky>();
    let table = super::new_table(&mut w, &area, "Orders");
    let other = super::new_table(&mut w, &area, "Other");
    let row = id_of!(Row, created(&mut w, new_row(&table, Vec::new())));
    let page = w.row_page(&table, &row).unwrap();
    add_text(&mut w, &page, None, "Budget");
    let mut w = Workspace::open(w.into_store()).unwrap();
    w.store.unreadable = Some(Document::Table(other));
    apply(&mut w, super::changes::remove_row(&table, &row)).unwrap();
    assert!(
        w.search("Budget", crate::Found::Text, 1)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn reverting_disconnected_moves_cannot_give_two_rows_the_same_page() {
    let (mut w, area, _) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let [a, b, c] = ["A", "B", "C"].map(|name| super::new_table(&mut w, &area, name));
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    let first = apply(&mut w, moved_rows(&a, vec![row], &b)).unwrap();
    let Some(Created::Rows(rows)) = first.created else {
        panic!()
    };
    let rows = id_of!(Rows, created(&mut w, moved_rows(&b, rows, &c)));
    let last = apply(&mut w, moved_rows(&c, rows, &b)).unwrap();
    assert_eq!(
        w.revert(&owner, &[first.action, last.action]),
        Err(crate::Error::Conflict)
    );
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, b);
    for table in [a, c] {
        assert!(w.rows(&table, &super::row_query()).unwrap().rows.is_empty());
    }
}

#[test]
fn purging_the_destination_after_undo_keeps_the_original_page() {
    let (mut w, area, _) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let [a, b] = ["A", "B"].map(|name| super::new_table(&mut w, &area, name));
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    add_text(&mut w, &page, None, "Budget");
    apply(&mut w, moved_rows(&a, vec![row], &b)).unwrap();
    w.undo(&owner).unwrap().unwrap();
    let gone = apply(&mut w, Mutation::DeleteTable { block: b }).unwrap();
    w.purge_trash(&owner, &gone.action).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.page_excerpt(&page).unwrap().as_deref(), Some("Budget"));
    agrees(&mut w, "purge after undo");
}

#[test]
fn a_moved_page_survives_purging_the_origin_and_an_undone_destination() {
    let (mut w, area, on) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let from = super::new_table(&mut w, &area, "Open");
    let Created::Block { block: to, .. } = created(&mut w, table_block(&on, "Done")) else {
        panic!()
    };
    let last = super::new_table(&mut w, &area, "Archive");
    let row = id_of!(Row, created(&mut w, new_row(&from, Vec::new())));
    let page = w.row_page(&from, &row).unwrap();
    add_text(&mut w, &page, None, "Budget");
    let add = Mutation::AddComment {
        page: page.clone(),
        text: "Budget".into(),
        id: None,
        answers: None,
    };
    apply(&mut w, add).unwrap();
    let moved = apply(&mut w, moved_rows(&from, vec![row.clone()], &to)).unwrap();
    w.revert(&owner, slice::from_ref(&moved.action)).unwrap();
    assert_eq!(
        w.restore(&owner, &on, &moved.action),
        Err(crate::Error::NoChange)
    );
    apply(&mut w, moved_rows(&from, vec![row], &last)).unwrap();
    for (block, count) in [(from, 1), (to, 1), (last, 0)] {
        let deleted = apply(&mut w, Mutation::DeleteTable { block }).unwrap();
        w.purge_trash(&owner, &deleted.action).unwrap();
        w = Workspace::open(w.into_store()).unwrap();
        if count == 1 {
            assert_eq!(w.views(&page, 0, 9).unwrap().len(), 1);
            assert_eq!(w.comments(&page).unwrap().len(), 1);
        } else {
            use crate::Store;
            for doc in [
                Document::Page(page.clone()),
                Document::Comments(page.clone()),
            ] {
                assert!(w.store.chunks(&doc).unwrap().is_empty());
            }
        }
        for kind in [crate::Found::Text, crate::Found::Comment] {
            assert_eq!(w.search("Budget", kind, 9).unwrap().len(), count);
        }
        agrees(&mut w, "purge");
    }
}

#[test]
fn restoring_a_reverted_stop_cannot_make_the_row_visible_to_its_reader() {
    check_reverted_stop(true);
}

#[test]
fn purging_a_reverted_stop_preserves_the_page_and_comment() {
    check_reverted_stop(false);
}

fn check_reverted_stop(restore: bool) {
    let mut shop = Shop::new();
    let w = &mut shop.w;
    let owner = Actor::Person(w.owner().clone());
    let (area, on) = super::new_page(w);
    let a = super::new_table(w, &area, "A");
    let c = super::new_table(w, &area, "C");
    let Created::Block { block: b, .. } = created(w, table_block(&on, "B")) else {
        panic!()
    };
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants: vec![Grant {
            target: Target::Table(b.clone()),
            allows: Allows {
                read: true,
                ..Default::default()
            },
        }],
        sensitive: vec![],
    };
    apply(
        w,
        Mutation::SetRole {
            role: shop.role.clone(),
            setup,
        },
    )
    .unwrap();
    let title = w.first_field(&a).unwrap().unwrap();
    let row = id_of!(
        Row,
        created(w, new_row(&a, vec![(title, Cell::Text("Juniper".into()))]))
    );
    let page = w.row_page(&a, &row).unwrap();
    add_text(w, &page, None, "Acacia");
    let add = Mutation::AddComment {
        page: page.clone(),
        text: "Tree".into(),
        id: None,
        answers: None,
    };
    apply(w, add).unwrap();
    let first = apply(w, moved_rows(&a, vec![row.clone()], &b)).unwrap();
    let Some(Created::Rows(rows)) = first.created else {
        panic!()
    };
    let last = apply(w, moved_rows(&b, rows, &c)).unwrap();
    w.revert(&owner, &[last.action, first.action.clone()])
        .unwrap();
    apply(w, moved_rows(&a, vec![row], &c)).unwrap();
    let gone = apply(w, Mutation::DeleteTable { block: a }).unwrap();
    w.purge_trash(&owner, &gone.action).unwrap();
    if restore {
        let result = w.restore(&owner, &on, &first.action);
        let filter = json!({"table":b.to_string(),"search":"Juniper"});
        let rows = w.cli(shop.actor.clone(), "table rows", filter).unwrap().0;
        assert_eq!(rows["count"], 0);
        assert_eq!(shop.found(json!({"search":"Acacia"})), json!({"pages":[]}));
        assert_eq!(result, Err(crate::Error::NoChange));
    } else {
        let gone = apply(w, Mutation::DeleteTable { block: b }).unwrap();
        w.purge_trash(&owner, &gone.action).unwrap();
    }
    let mut w = Workspace::open(shop.w.into_store()).unwrap();
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, c);
    assert_eq!(w.page_excerpt(&page).unwrap().as_deref(), Some("Acacia"));
    assert_eq!(w.comments(&page).unwrap()[0].text, "Tree");
}

#[test]
fn restoring_the_version_between_undo_and_redo_keeps_the_moved_row() {
    let (mut w, area, on) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let a = super::new_table(&mut w, &area, "A");
    let Created::Block { block: b, .. } = created(&mut w, table_block(&on, "B")) else {
        panic!()
    };
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    add_text(&mut w, &page, None, "Acacia");
    apply(&mut w, moved_rows(&a, vec![row], &b)).unwrap();
    let undone = w.undo(&owner).unwrap().unwrap();
    w.redo(&owner).unwrap().unwrap();
    let result = w.restore(&owner, &on, &undone.action);
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.rows(&b, &super::row_query()).unwrap().rows.len(), 1);
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, b);
    assert_eq!(result, Err(crate::Error::NoChange));
}

#[test]
fn reverting_an_undo_after_moving_back_never_leaves_both_tables_empty() {
    let (mut w, area, _) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let [a, b] = ["A", "B"].map(|name| super::new_table(&mut w, &area, name));
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    add_text(&mut w, &page, None, "Acacia");
    let rows = id_of!(Rows, created(&mut w, moved_rows(&a, vec![row], &b)));
    let undone = w.undo(&owner).unwrap().unwrap();
    w.redo(&owner).unwrap().unwrap();
    apply(&mut w, moved_rows(&b, rows, &a)).unwrap();
    assert_eq!(
        w.revert(&owner, &[undone.action]),
        Err(crate::Error::Conflict)
    );
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, a);
}

#[test]
fn reverting_a_trash_restore_keeps_a_row_moved_into_the_table_since() {
    let (mut w, area, _) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let [a, b] = ["A", "B"].map(|name| super::new_table(&mut w, &area, name));
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    add_text(&mut w, &page, None, "Acacia");
    let deleted = apply(&mut w, Mutation::DeleteTable { block: b.clone() }).unwrap();
    let returned = w.restore_trash(&owner, &deleted.action).unwrap();
    apply(&mut w, moved_rows(&a, vec![row], &b)).unwrap();
    assert_eq!(
        w.revert(&owner, &[returned.action]),
        Err(crate::Error::Conflict)
    );
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, b);
    assert_eq!(w.page_excerpt(&page).unwrap().as_deref(), Some("Acacia"));
}

#[test]
fn reverting_a_duplicate_keeps_later_arrivals_after_their_origins_are_purged() {
    let (mut w, area, on) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let [a, c] = ["A", "C"].map(|name| super::new_table(&mut w, &area, name));
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    add_text(&mut w, &page, None, "Acacia");
    let copy = Mutation::DuplicateTable {
        id: None,
        page: on,
        after: None,
        table: c,
        name: "B".into(),
        tabs: Vec::new(),
    };
    let made = apply(&mut w, copy).unwrap();
    let Some(Created::Block { block: b, .. }) = made.created else {
        panic!()
    };
    apply(&mut w, moved_rows(&a, vec![row], &b)).unwrap();
    let gone = apply(&mut w, Mutation::DeleteTable { block: a }).unwrap();
    w.purge_trash(&owner, &gone.action).unwrap();
    assert_eq!(
        w.revert(&owner, &[made.action]),
        Err(crate::Error::Conflict)
    );
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, b);
}

#[test]
fn comparing_a_destination_shows_only_rows_that_restore_would_bring_back() {
    let (mut w, area, on) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let from = super::new_table(&mut w, &area, "Open");
    let Created::Block { block: to, .. } = created(&mut w, table_block(&on, "Done")) else {
        panic!()
    };
    let row = id_of!(Row, created(&mut w, new_row(&from, Vec::new())));
    let moved = apply(&mut w, moved_rows(&from, vec![row], &to))
        .unwrap()
        .action;
    w.revert(&owner, slice::from_ref(&moved)).unwrap();
    let crate::Restored::Asks(told) = w.restore_told(&owner, (&on, &moved), false, None).unwrap()
    else {
        panic!()
    };
    assert!(told.mark.is_empty());
    assert_eq!(
        told.left.unwrap().notices,
        ["Moved rows stay in their current Tables."]
    );
    let (docs, changes) = w.compared_documents(&on, &moved).unwrap();
    assert!(changes.is_empty());
    let mut preview = Workspace::open_unsearched(crate::MemoryStore::holding(docs)).unwrap();
    assert!(
        preview
            .rows(&to, &super::row_query())
            .unwrap()
            .rows
            .is_empty()
    );
}

#[test]
fn reverting_a_table_and_its_incoming_move_returns_the_written_row() {
    let (mut w, area, on) = started::<Flaky>();
    let owner = Actor::Person(w.owner().clone());
    let a = super::new_table(&mut w, &area, "A");
    let row = id_of!(Row, created(&mut w, new_row(&a, Vec::new())));
    let page = w.row_page(&a, &row).unwrap();
    add_text(&mut w, &page, None, "Acacia");
    let made = apply(&mut w, table_block(&on, "B")).unwrap();
    let Some(Created::Block { block: b, .. }) = made.created else {
        panic!()
    };
    let moved = apply(&mut w, moved_rows(&a, vec![row], &b)).unwrap();
    w.revert(&owner, &[moved.action, made.action]).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, a);
    assert_eq!(w.page_excerpt(&page).unwrap().as_deref(), Some("Acacia"));
    assert_eq!(w.search("Acacia", crate::Found::Text, 2).unwrap().len(), 1);
    w.undo(&owner).unwrap().unwrap();
    assert_eq!(w.row_place(&page).unwrap().unwrap().table, b);
    assert_eq!(w.search("Acacia", crate::Found::Text, 2).unwrap().len(), 1);
}

#[test]
fn opening_an_old_index_recomputes_embedded_results_before_search() {
    use crate::{Found, SectionEdit, Store, model, section};
    let (mut w, _, page) = started::<Flaky>();
    let (block, _) = add_text(&mut w, &page, None, "");
    apply(
        &mut w,
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Value {
                at: 1,
                formula: r#"IF(0.1+0.2=0.3,"equal","different")"#.into(),
            }],
        },
    )
    .unwrap();
    let doc = w.doc(&Document::Page(page.clone())).unwrap();
    let object = model::section_object(doc, block.as_str()).unwrap();
    let run = section::value_runs(doc, &object).unwrap().remove(0);
    section::set_value(doc, &object, &run, "different").unwrap();
    let index = w.block_entries([(page.clone(), block)]).unwrap();
    w.write_unrecorded(&[Document::Page(page)], &index).unwrap();
    let mut store = w.into_store();
    store.index(&[], Some(14)).unwrap();
    let mut w = Workspace::open(store).unwrap();
    assert_eq!(w.search("equal", Found::Text, 9).unwrap().len(), 1);
    assert!(w.search("different", Found::Text, 9).unwrap().is_empty());
}
