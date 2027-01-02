use crate::common::*;
use liquid_core::{Document, Error, LibraryItem, Mutation, Place, Purge};

#[test]
fn deleting_a_page_takes_its_tables_and_undo_restores_them() {
    let (mut w, area, home) = private_page("Home");
    let (id, view) = table(&mut w, &home, "Costs");
    let other = page(&mut w, &area, "Elsewhere");
    let (_, shown) = block(
        &mut w,
        Mutation::AddTableView {
            page: other.clone(),
            after: None,
            table: id.clone(),
            title: String::new(),
            tabs: Vec::new(),
        },
    );
    let actor = scribe(&mut w, liquid_core::Template::CanEdit);
    let before = w.library(&area).unwrap();
    apply(&mut w, Mutation::DeletePage { page: home.clone() }).unwrap();
    assert!(w.database(&id).unwrap().is_none());
    assert_eq!(w.view(&other, &shown).unwrap().unwrap().block, id);
    w.cli(actor, "page read", serde_json::json!({"page":other}))
        .unwrap();
    w.export_markdown(&other, false).unwrap();
    w.markdown_of_views(&other, &shown, &shown).unwrap();
    for template in [false, true] {
        apply(
            &mut w,
            Mutation::DuplicatePage {
                page: other.clone(),
                template,
                id: None,
            },
        )
        .unwrap();
        w.undo(&owner()).unwrap().unwrap();
    }
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(w.library(&area).unwrap(), before);
    assert_eq!(w.view(&other, &shown).unwrap().unwrap().block, id);
    assert_eq!(w.view(&home, &view).unwrap().unwrap().block, id);
}

#[test]
fn the_place_neither_grants_access_nor_identifies_a_hidden_page() {
    use liquid_core::{Grant, Origin, Request, Target, Template};
    use serde_json::json;
    let (mut w, _, home) = private_page("Home");
    let (id, view) = table(&mut w, &home, "Costs");
    let read =
        |w: &mut Workspace, actor| w.cli(actor, "table read", json!({"table": id})).unwrap().0;
    let add = Mutation::AddTab {
        target: (home.clone(), view.clone()).into(),
        after: None,
        setup: Box::new(liquid_core::TabSetup::of(liquid_core::Layout::Board)),
    };
    apply(&mut w, add).unwrap();
    assert_eq!(read(&mut w, owner())["tabs"][0]["layout"], "board");
    let actor = scribe(&mut w, Template::CanEdit);
    let list = |w: &mut Workspace| w.cli(actor.clone(), "tables", json!({})).unwrap().0;
    assert_eq!(list(&mut w)[0]["under"], json!(home));
    let grant = Grant {
        target: Target::Table(id.clone()),
        allows: READ,
    };
    let narrow = role(&mut w, vec![grant.clone()], vec![]);
    allow_role(&mut w, narrow);
    let shown = list(&mut w);
    assert_eq!(shown[0]["id"], json!(id));
    assert!(shown[0].get("under").is_none());
    let limited = read(&mut w, actor.clone());
    assert_eq!(limited["views"], json!([]));
    assert_eq!(limited["tabs"][0]["layout"], "table");
    assert!(!limited.to_string().contains(home.as_str()));
    assert!(!limited.to_string().contains(view.as_str()));
    apply(
        &mut w,
        Mutation::RemoveView {
            page: home.clone(),
            view: view.clone(),
        },
    )
    .unwrap();
    assert_eq!(read(&mut w, owner())["tabs"][0]["layout"], "board");
    assert_eq!(read(&mut w, actor.clone()), limited);
    w.undo(&owner()).unwrap().unwrap();
    allow_role(&mut w, Template::CanEdit.id());
    let delete = Request {
        actor: actor.clone(),
        origin: Origin::Cli,
        mutation: Mutation::DeletePage { page: home.clone() },
    };
    apply(
        &mut w,
        Mutation::ProtectTable {
            table: id.clone(),
            roles: vec![],
        },
    )
    .unwrap();
    assert!(matches!(w.apply(delete.clone()), Err(Error::Denied { .. })));
    assert!(w.proposals().unwrap().is_empty());
    assert!(w.database(&id).unwrap().is_some());
    let edit = Grant {
        target: Target::Page(home.clone()),
        allows: EDIT,
    };
    let [mut w, cases] = devices(w);
    for (mut w, held) in devices(cases)
        .into_iter()
        .zip([vec![], vec![liquid_core::Sensitive::Deletion]])
    {
        let approval = !held.is_empty();
        let restricted = role(&mut w, vec![edit.clone(), grant.clone()], held);
        allow_role(&mut w, restricted);
        w.apply(Request {
            mutation: Mutation::RemoveView {
                page: home.clone(),
                view: view.clone(),
            },
            ..delete.clone()
        })
        .unwrap();
        let proposals = w.proposals().unwrap();
        assert_eq!(proposals.len(), usize::from(approval));
        if let Some(pending) = proposals.first() {
            w.approve(&owner(), &liquid_core::Permission::Owner, &pending.id)
                .unwrap();
        }
        assert!(w.view(&home, &view).unwrap().is_none());
        assert_eq!(read(&mut w, owner())["tabs"][0]["layout"], "table");
    }
    apply(&mut w, Mutation::UnprotectTable { table: id }).unwrap();
    w.apply(delete).unwrap();
    assert!(told_in_proposals(&mut w, &actor).contains("Costs"));
    let pending = w.proposals().unwrap().remove(0).id;
    let (later, _) = table(&mut w, &home, "Later");
    assert!(matches!(
        w.approve(&owner(), &liquid_core::Permission::Owner, &pending),
        Err(Error::Refused(_))
    ));
    assert!(w.database(&later).unwrap().is_some());
}

#[test]
fn a_table_opens_before_its_page_arrives() {
    let (w, area, _) = private_page("Home");
    let [mut a, mut b] = devices(w);
    let home = page(&mut a, &area, "Other");
    let (id, _) = table(&mut a, &home, "Costs");
    for doc in [
        Document::Workspace,
        Document::Area(area),
        Document::Table(id.clone()),
    ] {
        receive(&mut b, &mut a, &doc);
    }
    let read = b
        .cli(owner(), "table read", serde_json::json!({"table": id}))
        .unwrap()
        .0;
    assert_eq!(read["views"], serde_json::json!([]));
    assert_eq!(read["tabs"][0]["layout"], "table");
}

#[test]
fn a_duplicate_keeps_its_own_tabs_when_it_moves_away_from_its_view() {
    use liquid_core::{Layout, Permission, TabSetup, TabTarget};
    let (mut w, area, home) = private_page("Home");
    let table = table_in_area(&mut w, &area, "Costs");
    let opened = |w: &mut Workspace, id| w.table_view(&Permission::Owner, id).unwrap().1.tabs;
    let add = Mutation::AddTab {
        target: TabTarget::Table {
            block: table.clone(),
        },
        after: None,
        setup: Box::new(TabSetup::of(Layout::Board)),
    };
    let added = apply(&mut w, add).unwrap();
    let entry = &entries(&mut w)[0];
    assert!(entry.title.contains("Costs") && entry.revertable);
    let shown = opened(&mut w, &table);
    let copy = Mutation::DuplicateTable {
        id: None,
        page: home.clone(),
        after: None,
        table: table.clone(),
        name: "Copy".into(),
        tabs: Vec::new(),
    };
    let (copy, view) = block(&mut w, copy);
    apply(&mut w, Mutation::RemoveView { page: home, view }).unwrap();
    assert_eq!(opened(&mut w, &copy), shown);
    w.undo(&owner()).unwrap().unwrap();
    let away = Mutation::MoveTable {
        block: copy.clone(),
        parent: None,
        place: Place::Last,
    };
    apply(&mut w, away).unwrap();
    w.revert(&owner(), &[added.action]).unwrap();
    assert_eq!(opened(&mut w, &table).len(), 1);
    assert_eq!(opened(&mut w, &copy), shown);
}

#[test]
fn a_row_takes_its_own_tables_with_it() {
    let (mut w, area, home) = private_page("Home");
    let (block, _) = table(&mut w, &home, "Trips");
    let row = row(&mut w, &block);
    let trip = w.row_page(&block, &row).unwrap();
    let (costs, view) = table(&mut w, &trip, "Costs");
    apply(
        &mut w,
        Mutation::RemoveView {
            page: trip.clone(),
            view,
        },
    )
    .unwrap();
    assert!(w.rows(&block, &all()).unwrap().rows[0].page);
    assert_eq!(
        w.row_dependents(&block, &row).unwrap(),
        [liquid_core::Dependent::Table(costs.clone(), "Costs".into())]
    );
    w.undo(&owner()).unwrap().unwrap();
    let before = w.library(&area).unwrap();
    assert!(before.contains(&(liquid_core::LibraryItem::Table(costs.clone()), Some(trip))));
    let moving = |to: &_| super::moved_rows::moving(&block, std::slice::from_ref(&row), to, vec![]);
    assert_eq!(apply(&mut w, moving(&costs)).unwrap_err(), Error::Nested);
    apply(
        &mut w,
        Mutation::RemoveRow {
            block: block.clone(),
            row: row.clone(),
        },
    )
    .unwrap();
    assert!(w.database(&costs).unwrap().is_none());
    w.undo(&owner()).unwrap().unwrap();
    assert!(w.database(&costs).unwrap().is_some());
    assert_eq!(w.library(&area).unwrap(), before);
    apply(&mut w, Mutation::DeletePage { page: home }).unwrap();
    assert!(w.tables().unwrap().is_empty());
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(w.library(&area).unwrap(), before);
    let other = crate::common::area(&mut w, "Other");
    let target = table_in_area(&mut w, &other, "Moved");
    apply(&mut w, moving(&target)).unwrap();
    let next = page(&mut w, &area, "Next");
    let place_next = |place| Mutation::MovePage {
        page: next.clone(),
        parent: None,
        place,
    };
    apply(&mut w, place_next(Place::First)).unwrap();
    let anchor = LibraryItem::Table(costs);
    apply(&mut w, place_next(Place::After(anchor.clone()))).unwrap();
    let mut order = w.library(&area).unwrap();
    order.retain(|(_, parent)| parent.is_none());
    let at = order.iter().position(|(id, _)| *id == anchor).unwrap();
    assert_eq!(order[at + 1], (LibraryItem::Page(next), None));
}

#[test]
fn pages_and_tables_share_one_order_and_concurrent_moves_converge() {
    use liquid_core::LibraryItem::{Page, Table};
    let (mut w, a, first) = private_page("First");
    let id = table_in_area(&mut w, &a, "Costs");
    let last = page(&mut w, &a, "Last");
    let ordered = |w: &mut Workspace| w.library(&a).unwrap();
    let initial = vec![
        (Page(first.clone()), None),
        (Table(id.clone()), None),
        (Page(last.clone()), None),
    ];
    assert_eq!(ordered(&mut w), initial);
    let moving = |parent, place| Mutation::MoveTable {
        block: id.clone(),
        parent,
        place,
    };
    apply(&mut w, moving(None, Place::First)).unwrap();
    apply(
        &mut w,
        Mutation::MovePage {
            page: last.clone(),
            parent: None,
            place: Place::After(Table(id.clone())),
        },
    )
    .unwrap();
    assert_eq!(
        ordered(&mut w),
        [initial[1].clone(), initial[2].clone(), initial[0].clone()]
    );
    apply(&mut w, moving(None, Place::After(Page(last.clone())))).unwrap();
    assert_eq!(
        ordered(&mut w),
        [initial[2].clone(), initial[1].clone(), initial[0].clone()]
    );
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ordered(&mut w)[0], initial[1]);
    let elsewhere = area(&mut w, "Elsewhere");
    let outside = page(&mut w, &elsewhere, "Other");
    assert_eq!(
        apply(&mut w, moving(Some(outside), Place::Last)).unwrap_err(),
        Error::NotFound
    );
    let [mut w, mut other] = devices(w);
    apply(&mut w, moving(Some(first.clone()), Place::Last)).unwrap();
    apply(&mut other, moving(Some(last.clone()), Place::Last)).unwrap();
    exchange(&mut w, &mut other, [Document::Area(a.clone())]);
    let items = ordered(&mut w);
    assert_eq!(items, ordered(&mut other));
    let homes: Vec<_> = items
        .into_iter()
        .filter(|(item, _)| *item == Table(id.clone()))
        .collect();
    assert_eq!(homes.len(), 1);
    assert!([Some(first), Some(last)].contains(&homes[0].1));
}

#[test]
fn purging_a_deleted_page_removes_its_tables_and_spares_other_tables() {
    use liquid_core::Store;
    let (mut w, _, home) = private_page("Home");
    let (id, _) = table(&mut w, &home, "Costs");
    let r = row(&mut w, &id);
    let trip = w.row_page(&id, &r).unwrap();
    let (nested, _) = table(&mut w, &trip, "Hotels");
    let (other, _) = table(&mut w, &home, "Other");
    move_to_area(&mut w, &other);
    apply(&mut w, Mutation::DeletePage { page: home.clone() }).unwrap();
    w.purge(&owner(), &Purge::Page(home)).unwrap();
    let mut store = w.into_store();
    for gone in [
        Document::Table(id),
        Document::Table(nested),
        Document::Page(trip),
    ] {
        assert!(store.chunks(&gone).unwrap().is_empty(), "{gone:?}");
    }
    assert!(!store.chunks(&Document::Table(other)).unwrap().is_empty());
}

#[test]
fn a_table_restored_beside_another_devices_deletion_can_move_and_go() {
    let (mut w, area, home) = private_page("Home");
    let (id, _) = table(&mut w, &home, "Costs");
    let [mut a, mut b] = devices(w);
    for _ in 0..5 {
        page(&mut b, &area, "More");
    }
    let delete = Mutation::DeleteTable { block: id.clone() };
    apply(&mut b, delete.clone()).unwrap();
    apply(&mut a, delete).unwrap();
    a.undo(&owner()).unwrap().unwrap();
    exchange(
        &mut a,
        &mut b,
        [
            Document::Workspace,
            Document::Area(area.clone()),
            Document::Page(home.clone()),
            Document::Table(id.clone()),
        ],
    );
    assert_eq!(a.library(&area).unwrap(), b.library(&area).unwrap());
    apply(
        &mut a,
        Mutation::MoveTable {
            block: id.clone(),
            parent: Some(home),
            place: Place::First,
        },
    )
    .unwrap();
    apply(&mut a, Mutation::DeleteTable { block: id }).unwrap();
    assert!(a.tables().unwrap().is_empty());
}

#[test]
fn a_purged_table_does_not_prevent_deleting_the_restored_page() {
    use liquid_core::{Origin, Request, Template};
    let (mut w, _, home) = private_page("Home");
    let (id, _) = table(&mut w, &home, "Costs");
    let mutation = Mutation::DeletePage { page: home };
    apply(&mut w, mutation.clone()).unwrap();
    w.purge(&owner(), &Purge::Table(id)).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    let actor = scribe(&mut w, Template::CanEdit);
    w.apply(Request {
        actor,
        origin: Origin::Cli,
        mutation,
    })
    .unwrap();
}

#[test]
fn row_moves_on_two_devices_cannot_make_deleting_a_row_delete_its_table() {
    use super::moved_rows::move_rows;
    let (mut w, _, home) = private_page("Home");
    let mut branch = |name| {
        let (outer, _) = table(&mut w, &home, name);
        let id = row(&mut w, &outer);
        let page = w.row_page(&outer, &id).unwrap();
        let (inner, _) = table(&mut w, &page, &format!("Inside {name}"));
        (outer, id, page, inner)
    };
    let (t, x, _, a) = branch("First");
    let (u, y, q, b) = branch("Second");
    let [mut w, mut other] = devices(w);
    let moved = move_rows(&mut w, &t, &[x], &b, Vec::new());
    move_rows(&mut other, &u, &[y], &a, Vec::new());
    for doc in [
        Document::Workspace,
        Document::Table(u),
        Document::Table(a),
        Document::Page(q),
    ] {
        receive(&mut w, &mut other, &doc);
    }
    let remove = Mutation::RemoveRow {
        block: b.clone(),
        row: moved[0].clone(),
    };
    assert_eq!(apply(&mut w, remove).unwrap_err(), Error::Nested);
    assert_eq!(w.rows(&b, &all()).unwrap().count, 1);
}

#[test]
fn removing_the_home_view_keeps_the_current_tabs_each_time() {
    use liquid_core::{Layout, Permission, TabSetup};
    let (mut w, _, page) = private_page("Home");
    let (id, mut view) = table(&mut w, &page, "Costs");
    let opened = |w: &mut Workspace| w.table_view(&Permission::Owner, &id).unwrap().1.tabs;
    let add = |target, layout| Mutation::AddTab {
        target,
        after: None,
        setup: Box::new(TabSetup::of(layout)),
    };
    let mut own = None;
    for layout in [Layout::Board, Layout::List, Layout::Table] {
        let target = (page.clone(), view.clone()).into();
        apply(&mut w, add(target, layout)).unwrap();
        let before = opened(&mut w);
        apply(
            &mut w,
            Mutation::RemoveView {
                page: page.clone(),
                view,
            },
        )
        .unwrap();
        let after = opened(&mut w);
        assert_eq!(after, own.take().unwrap_or(before));
        if layout == Layout::Table {
            break;
        }
        if layout == Layout::List {
            let target = liquid_core::TabTarget::Table { block: id.clone() };
            apply(&mut w, add(target, Layout::Board)).unwrap();
            own = Some(opened(&mut w));
        }
        view = block(
            &mut w,
            Mutation::AddTableView {
                page: page.clone(),
                after: None,
                table: id.clone(),
                title: "Costs".into(),
                tabs: after.into_iter().map(|tab| tab.setup).collect(),
            },
        )
        .1;
    }
}
