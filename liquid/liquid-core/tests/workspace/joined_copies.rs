use liquid_core::{
    BlockId, BlockKind, Cell, Copied, CopiedPart, Created, Document, Error, FieldKind, Found,
    GroupLimit, HiddenGroup, Mutation, PageId, Permission, Place, View,
};

use super::joined::Desk;
use super::joined_changes::{at, move_row};
use crate::common::*;

fn made_page(w: &mut Workspace, make: Mutation) -> PageId {
    match created(w, make) {
        Created::Page(page) => page,
        other => panic!("a Page, not {other:?}"),
    }
}

fn save(w: &mut Workspace, page: &PageId, tables: &[(&BlockId, bool)]) -> PageId {
    let tables = tables.iter().map(|(table, rows)| CopiedPart {
        part: (*table).clone(),
        rows: *rows,
    });
    let save = Mutation::DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
        with: Copied {
            tables: tables.collect(),
            ..Copied::default()
        },
    };
    made_page(w, save)
}

fn from(w: &mut Workspace, template: &PageId) -> PageId {
    let area = w.areas().unwrap()[0].id.clone();
    let make = Mutation::CreatePageFrom {
        title: None,
        id: None,
        area,
        parent: None,
        template: template.clone(),
    };
    made_page(w, make)
}

fn only_view(w: &mut Workspace, page: &PageId) -> View {
    let views = w.views(page, 0, usize::MAX).unwrap().into_iter();
    let mut views = views.filter(|view| view.kind == BlockKind::Database);
    let view = views.next().expect("a View");
    assert!(views.next().is_none());
    view
}

type Named = (Option<String>, Vec<String>);

impl Desk {
    fn set_up(&mut self) {
        let status = self.column("Status").field;
        let name = Mutation::NameColumn {
            page: self.page.clone(),
            view: self.view.clone(),
            column: status.id.clone(),
            name: "State".into(),
        };
        apply(&mut self.w, name).unwrap();
        let hide = Mutation::ShowColumn {
            page: self.page.clone(),
            view: self.view.clone(),
            column: self.column("Customer").field.id,
            shown: false,
        };
        apply(&mut self.w, hide).unwrap();
        let mut values: Vec<_> = (status.options.iter())
            .map(|option| option.id.clone())
            .collect();
        values.reverse();
        let order = Mutation::OrderValues {
            page: self.page.clone(),
            view: self.view.clone(),
            column: status.id.clone(),
            values,
        };
        apply(&mut self.w, order).unwrap();
        let tab = self.w.view(&self.page, &self.view).unwrap().unwrap().tabs[0].clone();
        let group = Mutation::SetTabGroup {
            page: self.page.clone(),
            view: self.view.clone(),
            tab: tab.id,
            group: Some(status.id),
        };
        apply(&mut self.w, group).unwrap();
        let refund = at(&self.requests.id, &self.requests.rows[1]);
        move_row(self, refund, Place::First);
    }

    fn told(&mut self) -> (Vec<(String, bool)>, Vec<Named>) {
        let columns = self.tables(&Permission::Owner).columns;
        let told = (columns.iter())
            .map(|column| (column.field.name.clone(), column.shown))
            .collect();
        let shown = self.w.view(&self.page, &self.view).unwrap().unwrap();
        let by = shown.tabs[0].setup.group.clone().expect("a group");
        let options = columns.into_iter().find(|column| column.field.id == by);
        let options = options.expect("the column of the group").field.options;
        let groups = self.groups(&Permission::Owner, &all(), &by);
        let named = groups.into_iter().map(|found| {
            let name = match found.group.value {
                Cell::Select(value) => options
                    .iter()
                    .find(|option| option.id == value)
                    .map(|option| option.name.clone()),
                _ => None,
            };
            (name, found.names)
        });
        let named = named.collect();
        (told, named)
    }

    fn look_at(&mut self, page: &PageId) -> Vec<BlockId> {
        let view = only_view(&mut self.w, page);
        self.page = page.clone();
        self.view = view.id.clone();
        let tables = view.tables().to_vec();
        self.tickets.id = tables[0].clone();
        self.requests.id = tables[1].clone();
        tables
    }
}

#[test]
fn a_view_over_several_tables_keeps_its_setup_over_their_copies() {
    let mut desk = Desk::new();
    desk.set_up();
    let view = only_view(&mut desk.w, &desk.page);
    let empty = Mutation::SetTabEmptyGroups {
        page: desk.page.clone(),
        view: view.id,
        tab: view.tabs[0].id.clone(),
        field: desk.column("State").field.id,
        shown: false,
    };
    apply(&mut desk.w, empty).unwrap();
    let (told, order) = (desk.told(), desk.names(&all()));
    assert_eq!(order[0], "Refund");
    let first = [desk.tickets.id.clone(), desk.requests.id.clone()];
    let page = desk.page.clone();
    let template = save(&mut desk.w, &page, &[(&first[0], true), (&first[1], true)]);
    let second = desk.look_at(&template);
    assert_eq!(
        (desk.told(), desk.names(&all())),
        (told.clone(), order.clone())
    );
    let state = desk.column("State").field.id;
    let tab = only_view(&mut desk.w, &template).tabs[0].setup.clone();
    assert_eq!(tab.shows_empty_groups(&state), Some(false));
    let page = from(&mut desk.w, &template);
    let third = desk.look_at(&page);
    assert_eq!((desk.told(), desk.names(&all())), (told, order));
    for (at, table) in third.iter().enumerate() {
        assert!(![&first[at], &second[at]].contains(&table));
    }

    let gone = Mutation::DeleteTable {
        block: third[1].clone(),
    };
    apply(&mut desk.w, gone).unwrap();
    assert_eq!(only_view(&mut desk.w, &page).tables(), [third[0].clone()]);
}

#[test]
fn rows_two_devices_place_at_once_take_another_between_them_and_copies_keep_that() {
    for _ in 0..4 {
        let mut desk = Desk::new();
        let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
        let [login, dark, someday] = [0, 1, 2].map(|row| at(&tickets, &desk.tickets.rows[row]));
        let refund = at(&requests, &desk.requests.rows[1]);
        let store = desk.w.replace_store(Default::default());
        desk.w.replace_store(store.clone());
        let mut laptop = Workspace::open(store).unwrap();
        move_row(&mut desk, refund, Place::After(login.clone()));
        std::mem::swap(&mut desk.w, &mut laptop);
        move_row(&mut desk, someday, Place::After(login));
        let page = Document::Page(desk.page.clone());
        receive(&mut laptop, &mut desk.w, &page);
        receive(&mut desk.w, &mut laptop, &page);
        let order = desk.names(&all());
        std::mem::swap(&mut desk.w, &mut laptop);
        assert_eq!(desk.names(&all()), order);

        let first = match order[1].as_str() {
            "Refund" => at(&requests, &desk.requests.rows[1]),
            _ => at(&tickets, &desk.tickets.rows[2]),
        };
        move_row(&mut desk, dark, Place::After(first));
        let shown = [
            "Login fails",
            &order[1],
            "Dark mode",
            &order[2],
            "Printer jams",
        ];
        assert_eq!(desk.names(&all()), shown);
        let page = desk.page.clone();
        let copy = save(&mut desk.w, &page, &[(&tickets, true), (&requests, true)]);
        desk.look_at(&copy);
        assert_eq!(desk.names(&all()), shown);
    }
}

#[test]
fn a_limited_and_hidden_group_by_table_follows_the_copy_of_the_table() {
    let mut desk = Desk::new();
    let requests = |desk: &mut Desk| {
        let column = desk.column("Table").field;
        let mut values = column.options.into_iter();
        let value = values.find(|value| value.name == "Requests").unwrap();
        (column.id, Cell::Select(value.id))
    };
    let (column, before) = requests(&mut desk);
    let tab = desk.w.view(&desk.page, &desk.view).unwrap().unwrap().tabs[0].clone();
    let limit = Mutation::SetTabLimit {
        page: desk.page.clone(),
        view: desk.view.clone(),
        tab: tab.id.clone(),
        field: column.clone(),
        value: before.clone(),
        rows: Some(3),
    };
    apply(&mut desk.w, limit).unwrap();
    let hide = Mutation::SetTabHidden {
        page: desk.page.clone(),
        view: desk.view.clone(),
        tab: tab.id,
        field: column.clone(),
        value: before.clone(),
        hidden: true,
    };
    apply(&mut desk.w, hide).unwrap();
    let (page, tables) = (
        desk.page.clone(),
        [desk.tickets.id.clone(), desk.requests.id.clone()],
    );
    let template = save(
        &mut desk.w,
        &page,
        &[(&tables[0], true), (&tables[1], true)],
    );
    let copies = desk.look_at(&template);
    assert_ne!(copies[1], tables[1]);
    let (_, value) = requests(&mut desk);
    assert_ne!(value, before);
    let tab = only_view(&mut desk.w, &template).tabs[0].setup.clone();
    let hidden = HiddenGroup {
        field: column.clone(),
        value: value.clone(),
    };
    let limit = GroupLimit {
        field: column,
        value,
        rows: 3,
    };
    assert_eq!((tab.limits, tab.hidden), (vec![limit], vec![hidden]));
}

#[test]
fn a_table_that_stays_shared_stays_in_the_copied_view() {
    let mut desk = Desk::new();
    desk.set_up();
    let told = desk.told();
    let (page, shared) = (desk.page.clone(), desk.requests.id.clone());
    let own = desk.tickets.id.clone();
    let template = save(&mut desk.w, &page, &[(&own, true)]);
    let page = from(&mut desk.w, &template);
    let tables = desk.look_at(&page);
    assert_ne!(tables[0], own);
    assert_eq!(tables[1], shared);
    assert_eq!(desk.told(), told);
    let preview = desk.w.template_preview(&template).unwrap();
    assert_eq!(preview.shared, ["Requests"]);
    assert_eq!(preview.views[0].by.as_deref(), Some("State"));
}

#[test]
fn without_its_rows_a_table_leaves_no_place_of_a_row_in_the_view() {
    let mut desk = Desk::new();
    desk.set_up();
    let (page, own) = (desk.page.clone(), desk.requests.id.clone());
    let refund = desk.requests.rows[1].clone();
    let template = save(&mut desk.w, &page, &[(&own, false)]);
    desk.look_at(&template);
    assert_eq!(desk.names(&all()), ["Login fails", "Dark mode", "Someday"]);
    let view = only_view(&mut desk.w, &template);
    assert!(!format!("{view:?}").contains(refund.as_str()));
    let kept = only_view(&mut desk.w, &page);
    assert!(format!("{kept:?}").contains(refund.as_str()));
}

#[test]
fn every_table_of_a_view_is_offered_for_its_template() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let told = |desk: &mut Desk| {
        let choices = desk.w.template_choices(&page).unwrap().parts;
        let told = choices.into_iter();
        told.map(|part| (part.name, part.own, part.elsewhere))
            .collect::<Vec<_>>()
    };
    let named = |name: &str, own, elsewhere| (name.to_owned(), own, elsewhere);
    assert_eq!(
        told(&mut desk),
        [named("Tickets", true, 0), named("Requests", true, 0)]
    );
    let home = desk.home();
    let notes = super::common::page(&mut desk.w, &home, "Notes");
    let copy = Mutation::CopyBlock {
        page: notes,
        after: None,
        source: desk.page.clone(),
        view: desk.view.clone(),
    };
    apply(&mut desk.w, copy).unwrap();
    assert_eq!(
        told(&mut desk),
        [named("Tickets", false, 1), named("Requests", false, 1)]
    );
}

#[test]
fn a_view_elsewhere_takes_no_table_of_a_template() {
    let mut desk = Desk::new();
    let (page, view) = (desk.page.clone(), desk.view.clone());
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let template = save(&mut desk.w, &page, &[(&requests, true)]);
    let own = desk.look_at(&template)[1].clone();
    let choose = |page: &PageId, view: &View, tables: [&BlockId; 2]| Mutation::SetViewTables {
        page: page.clone(),
        view: view.id.clone(),
        tables: tables.map(BlockId::clone).to_vec(),
    };
    let outside = desk.w.view(&page, &view).unwrap().unwrap();
    let refused = apply(&mut desk.w, choose(&page, &outside, [&tickets, &own]));
    assert_eq!(refused.unwrap_err(), Error::NotAllowed);
    let inside = only_view(&mut desk.w, &template);
    apply(&mut desk.w, choose(&template, &inside, [&own, &tickets])).unwrap();
    let copy = Mutation::CopyBlock {
        page,
        after: None,
        source: template,
        view: inside.id,
    };
    assert_eq!(apply(&mut desk.w, copy).unwrap_err(), Error::NotAllowed);
}

#[test]
fn ids_of_a_template_name_only_the_rows_of_its_pages() {
    let (mut w, _, page) = private_page("Requests");
    let (requests, _) = table(&mut w, &page, "Requests");
    let ids = Mutation::AddIdField {
        block: requests.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: "REQ".into(),
        numbers: None,
    };
    row(&mut w, &requests);
    apply(&mut w, ids).unwrap();
    let kept = save(&mut w, &page, &[(&requests, true)]);
    let empty = save(&mut w, &page, &[(&requests, false)]);
    let own = only_view(&mut w, &kept).block;
    let prefix = |w: &mut Workspace, table: &BlockId| {
        let fields = w.database(table).unwrap().unwrap().fields;
        let field = fields.into_iter().find(|field| field.kind == FieldKind::Id);
        field.expect("an ID field").prefix
    };
    assert_eq!(prefix(&mut w, &own), "REQ");
    assert_eq!(w.rows_with_id("REQ-1").unwrap().len(), 1);
    assert_eq!(w.search("REQ-1", Found::Row, 9).unwrap().len(), 1);

    let mut prefixes = Vec::new();
    for template in [&kept, &kept, &empty] {
        let page = from(&mut w, template);
        let table = only_view(&mut w, &page).block;
        prefixes.push(prefix(&mut w, &table));
        let added = row(&mut w, &table);
        let rows = w.rows(&table, &all()).unwrap().rows;
        let last = rows.iter().find(|row| row.id == added).unwrap();
        let number = if *template == empty { 1 } else { 2 };
        let field = w.database(&table).unwrap().unwrap().fields;
        let field = field.into_iter().find(|field| field.kind == FieldKind::Id);
        let shown = match last.cell(&field.unwrap().id) {
            Some(Cell::Id(id)) => id.to_string(),
            other => panic!("an ID, not {other:?}"),
        };
        assert_eq!(shown, format!("{}-{number}", prefixes.last().unwrap()));
    }
    assert_eq!(prefixes, ["REQ2", "REQ3", "REQ4"]);
    let shared = save(&mut w, &page, &[]);
    let change = Mutation::SetTemplateTables {
        page: shared.clone(),
        with: Copied {
            tables: vec![CopiedPart {
                part: requests.clone(),
                rows: false,
            }],
            ..Copied::default()
        },
    };
    let changed = apply(&mut w, change).unwrap();
    let own = only_view(&mut w, &shared).block;
    assert_ne!(own, requests);
    assert_eq!(prefix(&mut w, &own), "REQ");
    w.revert(&owner(), &[changed.action]).unwrap();
    assert_eq!(only_view(&mut w, &shared).block, requests);
    assert_eq!(prefix(&mut w, &requests), "REQ");
}
