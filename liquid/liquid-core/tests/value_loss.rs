#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, Applied, AreaId, BlockId, Cell, Created, Error, FieldChange, FieldId, FieldKind, Loss,
    Mutation, NewOption, NumberFormat, OptionId, Origin, Permission, Proposal, Request, RowChange,
    RowId, Sensitive, TableChange, Template,
};

struct Desk {
    w: Workspace,
    area: AreaId,
    table: BlockId,
    agent: Actor,
}

impl Desk {
    fn new(rows: &[&str]) -> Self {
        let (mut w, area, _) = private_page("Launch");
        let table = table_in_area(&mut w, &area, "Tasks");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        for title in rows {
            let added = row(&mut w, &table);
            set_cell(&mut w, &table, &added, &name, Cell::Text((*title).into()));
        }
        let agent = scribe(&mut w, Template::CanEdit);
        Self {
            w,
            area,
            table,
            agent,
        }
    }

    fn filled(&mut self, name: &str, kind: FieldKind, values: &[Cell]) -> FieldId {
        let field = field(&mut self.w, &self.table, name, kind);
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        for (row, value) in rows.iter().zip(values) {
            set_cell(&mut self.w, &self.table, &row.id, &field, value.clone());
        }
        field
    }

    fn cells(&mut self, field: &FieldId) -> Vec<Cell> {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let cells = rows.iter().map(|row| row.cell(field).cloned());
        cells.map(|cell| cell.unwrap_or(Cell::Empty)).collect()
    }

    fn kind(&self, field: &FieldId, kind: FieldKind) -> Mutation {
        Mutation::SetFieldKind {
            block: self.table.clone(),
            field: field.clone(),
            kind,
            several: false,
        }
    }

    fn several(&self, field: &FieldId) -> Mutation {
        Mutation::SetFieldKind {
            block: self.table.clone(),
            field: field.clone(),
            kind: FieldKind::Select,
            several: true,
        }
    }

    fn pointed_at(&self, field: &FieldId, table: Option<&BlockId>) -> Mutation {
        Mutation::SetFieldLink {
            block: self.table.clone(),
            field: field.clone(),
            table: table.cloned(),
        }
    }

    fn one_value(&self, field: &FieldId, rest: Option<&str>) -> Mutation {
        Mutation::SetFieldSeveral {
            block: self.table.clone(),
            field: field.clone(),
            several: false,
            rest: rest.map(str::to_owned),
        }
    }

    fn ask(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        self.w.apply(Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        })
    }

    fn applies(&mut self, mutation: Mutation) {
        let applied = self.ask(mutation).unwrap();
        assert!(!matches!(applied.created, Some(Created::Proposal(_))));
        assert!(self.w.proposals().unwrap().is_empty());
    }

    fn waits(&mut self, mutation: Mutation) -> Proposal {
        let applied = self.ask(mutation).unwrap();
        assert!(matches!(applied.created, Some(Created::Proposal(_))));
        self.w.proposals().unwrap().remove(0)
    }

    fn loss(&mut self, proposal: &Proposal) -> Loss {
        self.w.proposed_loss(proposal).unwrap().unwrap()
    }

    fn allow(&mut self, proposal: &Proposal, told: Option<&str>) -> Result<Applied, Error> {
        self.w
            .approve_told(&owner(), &Permission::Owner, &proposal.id, told)
    }

    fn shown(&mut self, name: &str) -> Vec<String> {
        let read = self.w.database(&self.table).unwrap().unwrap();
        let known = read.fields.iter().find(|field| field.name == name).unwrap();
        let named = |id: &OptionId| {
            let option = known.options.iter().find(|option| option.id == *id);
            let name = option.unwrap().name.clone();
            let quoted = format!("\"{name}\"");
            if name.contains(',') { quoted } else { name }
        };
        let cells = self.cells(&known.id);
        let shown = cells.iter().map(|cell| match cell {
            Cell::Text(text) | Cell::Date(text) => text.clone(),
            Cell::Number(number) => number.to_string(),
            Cell::Select(option) => named(option),
            Cell::Options(options) => options.iter().map(named).collect::<Vec<_>>().join(", "),
            _ => String::new(),
        });
        shown.collect()
    }

    fn holds(&mut self, field: &FieldId, kind: FieldKind, several: bool) {
        let read = self.w.database(&self.table).unwrap().unwrap();
        let known = read.fields.iter().find(|known| known.id == *field).unwrap();
        assert_eq!((known.kind, known.several), (kind, several));
    }

    fn owners(&mut self, people: &[&str], held: &[&[usize]]) -> (BlockId, FieldId, Vec<RowId>) {
        let table = table_in_area(&mut self.w, &self.area, "People");
        let title = self.w.database(&table).unwrap().unwrap().fields[0]
            .id
            .clone();
        let named = people.iter().map(|name| {
            let added = row(&mut self.w, &table);
            set_cell(&mut self.w, &table, &added, &title, text(name));
            added
        });
        let named: Vec<RowId> = named.collect();
        let owners = field(&mut self.w, &self.table, "Owners", FieldKind::Link);
        let link = self.pointed_at(&owners, Some(&table));
        apply(&mut self.w, link).unwrap();
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        for (row, held) in rows.iter().zip(held) {
            if held.is_empty() {
                continue;
            }
            let links = held.iter().map(|&at| named[at].clone()).collect();
            set_cell(
                &mut self.w,
                &self.table,
                &row.id,
                &owners,
                Cell::Links(links),
            );
        }
        (table, owners, named)
    }

    fn labels(&mut self, held: &[&[usize]]) -> (FieldId, [Cell; 3]) {
        let labels = field(&mut self.w, &self.table, "Labels", FieldKind::Select);
        let several = Mutation::SetFieldSeveral {
            block: self.table.clone(),
            field: labels.clone(),
            several: true,
            rest: None,
        };
        apply(&mut self.w, several).unwrap();
        let names = ["Print", "Urgent", "Website"]
            .map(|name| option(&mut self.w, &self.table, &labels, name));
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        for (row, held) in rows.iter().zip(held) {
            let value = Cell::Options(held.iter().map(|&at| names[at].clone()).collect());
            set_cell(&mut self.w, &self.table, &row.id, &labels, value);
        }
        (labels, names.map(Cell::Select))
    }
}

fn text(value: &str) -> Cell {
    Cell::Text(value.into())
}

fn told(loss: &Loss) -> Vec<(&str, &str, &str)> {
    let lost = loss.fields.iter().flat_map(|field| &field.shown);
    lost.map(|lost| (&*lost.title, &*lost.from, &*lost.to))
        .collect()
}

#[test]
fn a_type_change_that_keeps_every_value_applies_at_once() {
    let mut desk = Desk::new(&["Press kit", "Pricing", "Beta", "Demo", "Video"]);
    let values = ["1,200", "about 5", "84.20", " 7 ", "-3"].map(text);
    let effort = desk.filled("Effort", FieldKind::Text, &values);
    desk.applies(desk.kind(&effort, FieldKind::Number));
    let kept = [1200., 84.2, 7., -3.].map(Cell::Number);
    let held = desk.cells(&effort);
    assert_eq!(held[1], text("about 5"));
    assert_eq!([&held[0], &held[2], &held[3], &held[4]], kept.each_ref());
    for kind in [FieldKind::Select, FieldKind::Text, FieldKind::Date] {
        desk.applies(desk.kind(&effort, kind));
        let read = ["1200", "about 5", "84.2", "7", "-3"];
        assert_eq!(desk.shown("Effort"), read, "{kind:?}");
        desk.holds(&effort, kind, false);
        let options = desk.cells(&effort).into_iter();
        let options = options.filter(|cell| matches!(cell, Cell::Select(_)));
        let expected = if kind == FieldKind::Select { 5 } else { 0 };
        assert_eq!(options.count(), expected, "{kind:?}");
    }
    let ready = ["yes", "No", "x", "later", ""].map(text);
    let ready = desk.filled("Ready", FieldKind::Text, &ready);
    desk.applies(desk.kind(&ready, FieldKind::Checkbox));
    let ticked = [true, false, true].map(Cell::Checkbox);
    let held = desk.cells(&ready);
    assert_eq!(held[..3], ticked);
    assert_eq!(held[3..], [text("later"), Cell::Empty]);
    desk.applies(desk.kind(&ready, FieldKind::Number));
    let counted = [Cell::Number(1.), Cell::Empty, Cell::Number(1.)];
    let held = desk.cells(&ready);
    assert_eq!(held[..3], counted);
    assert_eq!(held[3..], [text("later"), Cell::Empty]);
}

#[test]
fn a_type_change_that_alters_values_waits_and_names_them() {
    let mut desk = Desk::new(&["Mara", "Jonas", "Ida", "Paul", "Eva"]);
    let given = ["0660123", "12", "1,5", "+43660", "12345678901234567890"].map(text);
    let phone = desk.filled("Phone", FieldKind::Text, &given);
    let waiting = desk.waits(desk.kind(&phone, FieldKind::Number));
    assert_eq!(desk.cells(&phone), given);
    let loss = desk.loss(&waiting);
    assert_eq!((loss.fields[0].rows, &*loss.fields[0].name), (2, "Phone"));
    assert_eq!(loss.fields[0].kind, Some(FieldKind::Number));
    assert_eq!(
        told(&loss),
        [("Mara", "0660123", "660123"), ("Paul", "+43660", "43660"),]
    );
    desk.allow(&waiting, Some(&loss.mark)).unwrap();
    let kept = [
        Cell::Number(660_123.),
        Cell::Number(12.),
        given[2].clone(),
        Cell::Number(43660.),
        given[4].clone(),
    ];
    assert_eq!(desk.cells(&phone), kept);
    let points = [0., 1., 5.].map(Cell::Number);
    let points = desk.filled("Points", FieldKind::Number, &points);
    desk.ask(desk.kind(&points, FieldKind::Checkbox)).unwrap();
    let waiting = desk.w.proposals().unwrap().remove(0);
    let loss = desk.loss(&waiting);
    assert_eq!(told(&loss), [("Ida", "5", "checked")]);
}

#[test]
fn back_to_one_value_waits_only_while_a_row_holds_several() {
    let mut desk = Desk::new(&["Press kit", "Pricing", "Beta"]);
    let (labels, one) = desk.labels(&[&[0, 1], &[2], &[2, 1]]);
    let before = desk.cells(&labels);
    let waiting = desk.waits(desk.one_value(&labels, None));
    assert_eq!(desk.cells(&labels), before);
    let loss = desk.loss(&waiting);
    assert_eq!((loss.fields[0].rows, loss.fields[0].kind), (2, None));
    assert_eq!(
        told(&loss),
        [
            ("Press kit", "Print, Urgent", "Print"),
            ("Beta", "Urgent, Website", "Urgent"),
        ]
    );
    desk.allow(&waiting, Some(&loss.mark)).unwrap();
    let kept = [&one[0], &one[2], &one[1]].map(Clone::clone);
    assert_eq!(desk.cells(&labels), kept);
    desk.w.undo(&owner()).unwrap();
    assert_eq!(desk.cells(&labels), before);
    desk.w
        .deny(&owner(), &Permission::Owner, &waiting.id)
        .unwrap();
    desk.applies(desk.one_value(&labels, Some("More labels")));
    assert_eq!(desk.cells(&labels), kept);
    assert_eq!(desk.shown("More labels"), ["Urgent", "", "Website"]);
}

#[test]
fn the_type_a_field_already_has_never_narrows_it_to_one_value() {
    let mut desk = Desk::new(&["Press kit"]);
    let (labels, _) = desk.labels(&[&[0, 1]]);
    let before = desk.cells(&labels);
    let same = desk.kind(&labels, FieldKind::Select);
    assert_eq!(desk.ask(same).unwrap_err(), Error::NoChange);
    desk.holds(&labels, FieldKind::Select, true);
    assert_eq!(desk.cells(&labels), before);
}

#[test]
fn a_moved_value_without_a_name_is_kept_as_untitled() {
    let mut desk = Desk::new(&["Press kit"]);
    let (labels, one) = desk.labels(&[&[0, 1, 2]]);
    let Cell::Select(urgent) = &one[1] else {
        panic!("an option")
    };
    let unnamed = Mutation::SetOption {
        block: desk.table.clone(),
        field: labels.clone(),
        option: urgent.clone(),
        name: String::new(),
        color: 0,
    };
    apply(&mut desk.w, unnamed).unwrap();
    desk.applies(desk.one_value(&labels, Some("More labels")));
    assert_eq!(desk.cells(&labels), [one[0].clone()]);
    assert_eq!(desk.shown("More labels"), ["Untitled, Website"]);
}

#[test]
fn a_text_that_would_read_differently_as_several_values_waits() {
    let given = [
        "Print, Urgent",
        "1,200",
        "Mara, Jonas, Mara",
        "Urgent, Print",
        ",",
        "Print",
        "",
    ];
    let mut desk = Desk::new(&["A", "B", "C", "D", "E", "F", "G"]);
    let labels = desk.filled("Labels", FieldKind::Text, &given.map(text));
    let waiting = desk.waits(desk.several(&labels));
    assert_eq!(desk.shown("Labels"), given);
    let loss = desk.loss(&waiting);
    assert_eq!(
        told(&loss),
        [
            ("B", "1,200", "1, 200"),
            ("C", "Mara, Jonas, Mara", "Mara, Jonas"),
            ("D", "Urgent, Print", "Print, Urgent"),
            ("E", ",", ""),
        ]
    );
    desk.allow(&waiting, Some(&loss.mark)).unwrap();
    let read = desk.shown("Labels");
    assert_eq!(read[1..5], ["1, 200", "Mara, Jonas", "Print, Urgent", ""]);
    assert_eq!(
        [&read[0], &read[5], &read[6]],
        ["Print, Urgent", "Print", ""]
    );

    let mut desk = Desk::new(&["A", "B", "C"]);
    let given = ["Print, Urgent", "Print", "\"1,200\", Web"];
    let labels = desk.filled("Labels", FieldKind::Text, &given.map(text));
    desk.applies(desk.several(&labels));
    assert_eq!(desk.shown("Labels"), given);
    desk.holds(&labels, FieldKind::Select, true);
    let held = desk.cells(&labels).into_iter().map(|cell| match cell {
        Cell::Options(options) => options.len(),
        _ => 0,
    });
    assert_eq!(held.collect::<Vec<_>>(), [2, 1, 2]);
}

#[test]
fn links_that_would_become_their_names_wait_too() {
    let mut desk = Desk::new(&["Press kit", "Pricing"]);
    let (_, owners, named) = desk.owners(&["Mara", "Jonas", ""], &[&[0, 1, 2]]);
    let waiting = desk.waits(desk.one_value(&owners, Some("More owners")));
    let loss = desk.loss(&waiting);
    assert_eq!(
        told(&loss),
        [("Press kit", "Mara, Jonas, Untitled", "Mara")]
    );
    desk.allow(&waiting, Some(&loss.mark)).unwrap();
    assert_eq!(desk.shown("More owners"), ["Jonas, Untitled", ""]);
    let kept = [Cell::Links(vec![named[0].clone()]), Cell::Empty];
    assert_eq!(desk.cells(&owners), kept);
}

#[test]
fn a_link_field_pointed_elsewhere_waits_while_it_shows_linked_rows() {
    let mut desk = Desk::new(&["Press kit", "Pricing", "Beta"]);
    let (people, owners, named) = desk.owners(&["Mara", "Jonas"], &[&[0, 1], &[], &[1]]);
    let before = desk.cells(&owners);
    let places = table_in_area(&mut desk.w, &desk.area, "Places");
    for target in [None, Some(&places)] {
        let waiting = desk.waits(desk.pointed_at(&owners, target));
        assert_eq!(desk.cells(&owners), before);
        let loss = desk.loss(&waiting);
        assert_eq!((loss.fields[0].rows, loss.fields[0].kind), (2, None));
        assert!(loss.fields[0].links);
        assert_eq!(
            told(&loss),
            [("Press kit", "Mara, Jonas", ""), ("Beta", "Jonas", "")]
        );
        assert_eq!(desk.allow(&waiting, None), Err(Error::Loses));
        desk.w
            .deny(&owner(), &Permission::Owner, &waiting.id)
            .unwrap();
    }
    for gone in named {
        let gone = Mutation::RemoveRow {
            block: people.clone(),
            row: gone,
        };
        apply(&mut desk.w, gone).unwrap();
    }
    desk.applies(desk.pointed_at(&owners, Some(&places)));
}

#[test]
fn allowing_tells_two_links_of_the_same_name_apart() {
    let mut desk = Desk::new(&["Press kit"]);
    let (_, owners, named) = desk.owners(&["Mara", "Jonas", "Jonas"], &[&[0, 1]]);
    let waiting = desk.waits(desk.one_value(&owners, None));
    let seen = desk.loss(&waiting);
    let kit = desk.w.rows(&desk.table, &all()).unwrap().rows[0].id.clone();
    let other = Cell::Links(vec![named[0].clone(), named[2].clone()]);
    set_cell(&mut desk.w, &desk.table, &kit, &owners, other);
    let now = desk.loss(&waiting);
    assert_eq!(told(&now), told(&seen));
    assert_eq!(desk.allow(&waiting, Some(&seen.mark)), Err(Error::Loses));
    desk.allow(&waiting, Some(&now.mark)).unwrap();
    assert_eq!(desk.cells(&owners), [Cell::Links(vec![named[0].clone()])]);
}

#[test]
fn allowing_needs_what_would_be_lost_now() {
    let mut desk = Desk::new(&["Mara", "Jonas"]);
    let phone = desk.filled("Phone", FieldKind::Text, &["0660", "12"].map(text));
    let waiting = desk.waits(desk.kind(&phone, FieldKind::Number));
    let first = desk.loss(&waiting).mark;
    assert_eq!(desk.allow(&waiting, None), Err(Error::Loses));
    let jonas = desk.w.rows(&desk.table, &all()).unwrap().rows[1].id.clone();
    set_cell(&mut desk.w, &desk.table, &jonas, &phone, text("0699"));
    assert_eq!(desk.allow(&waiting, Some(&first)), Err(Error::Loses));
    assert_eq!(desk.cells(&phone), ["0660", "0699"].map(text));
    assert_eq!(desk.w.proposals().unwrap(), std::slice::from_ref(&waiting));
    let now = desk.loss(&waiting);
    assert_eq!(now.fields[0].rows, 2);
    let done = desk.allow(&waiting, Some(&now.mark)).unwrap();
    assert_eq!(desk.cells(&phone), [660., 699.].map(Cell::Number));
    let entry = entries(&mut desk.w).remove(0);
    assert_eq!(entry.actions, [done.action]);
    assert_eq!(entry.approver, Some(owner()));
}

#[test]
fn a_change_that_no_longer_loses_anything_needs_no_second_look() {
    let mut desk = Desk::new(&["Mara"]);
    let phone = desk.filled("Phone", FieldKind::Text, &[text("0660")]);
    let waiting = desk.waits(desk.kind(&phone, FieldKind::Number));
    let mara = desk.w.rows(&desk.table, &all()).unwrap().rows[0].id.clone();
    set_cell(&mut desk.w, &desk.table, &mara, &phone, text("660"));
    assert_eq!(desk.w.proposed_loss(&waiting).unwrap(), None);
    desk.allow(&waiting, None).unwrap();
    assert_eq!(desk.cells(&phone), [Cell::Number(660.)]);
}

#[test]
fn a_loss_shows_a_few_values_and_counts_them_all() {
    let names: Vec<String> = (0..40).map(|at| format!("Row {at}")).collect();
    let mut desk = Desk::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let values: Vec<Cell> = (0..40).map(|at| text(&format!("00{at}"))).collect();
    let code = desk.filled("Code", FieldKind::Text, &values);
    let waiting = desk.waits(desk.kind(&code, FieldKind::Number));
    let before = desk.loss(&waiting);
    assert_eq!(
        (before.fields[0].rows, before.fields[0].shown.len()),
        (40, 5)
    );
    let last = desk.w.rows(&desk.table, &all()).unwrap().rows[39]
        .id
        .clone();
    set_cell(&mut desk.w, &desk.table, &last, &code, text("0099"));
    let after = desk.loss(&waiting);
    assert_eq!(after.fields, before.fields);
    assert_ne!(after.mark, before.mark);
}

#[test]
fn values_are_neither_stored_in_the_proposal_nor_kept_after_the_table_is_gone() {
    let mut desk = Desk::new(&["Mara"]);
    let phone = desk.filled("Phone", FieldKind::Text, &[text("0660123")]);
    let waiting = desk.waits(desk.kind(&phone, FieldKind::Number));
    assert!(!format!("{waiting:?}").contains("0660123"));
    let listed = desk
        .w
        .cli(desk.agent.clone(), "proposals", serde_json::json!({}));
    assert!(!listed.unwrap().0.to_string().contains("0660123"));
    let table = desk.table.clone();
    apply(&mut desk.w, Mutation::DeleteTable { block: table }).unwrap();
    assert_eq!(desk.w.proposed_loss(&waiting).unwrap(), None);
    assert!(matches!(desk.allow(&waiting, None), Err(Error::Refused(_))));
}

#[test]
fn a_role_without_the_hold_on_deletions_and_a_person_change_values_at_once() {
    let mut desk = Desk::new(&["Mara"]);
    let phone = desk.filled("Phone", FieldKind::Text, &[text("0660")]);
    let mut roles = desk.w.roles().unwrap().into_iter();
    let edit = roles.find(|role| role.id == Template::CanEdit.id());
    let grants = edit.unwrap().setup.grants;
    let free = role(&mut desk.w, grants, vec![Sensitive::Permission]);
    allow_role(&mut desk.w, free);
    desk.applies(desk.kind(&phone, FieldKind::Number));
    assert_eq!(desk.cells(&phone), [Cell::Number(660.)]);

    let mut desk = Desk::new(&["Mara"]);
    let phone = desk.filled("Phone", FieldKind::Text, &[text("0660")]);
    let change = desk.kind(&phone, FieldKind::Number);
    apply(&mut desk.w, change).unwrap();
    assert_eq!(desk.cells(&phone), [Cell::Number(660.)]);
}

fn turned(field: &FieldId, kind: FieldKind) -> FieldChange {
    FieldChange {
        field: field.clone(),
        added: false,
        name: "Labels".into(),
        kind,
        several: false,
        format: NumberFormat::default(),
        link: None,
        formula: String::new(),
        found: true,
    }
}

impl Desk {
    fn found(&mut self, kind: FieldKind, held: &[Cell]) -> (FieldId, Vec<RowId>) {
        let field = FieldId::new().unwrap();
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let rows: Vec<RowId> = rows.into_iter().map(|row| row.id).collect();
        let cells = rows.iter().zip(held);
        let change = TableChange {
            fields: vec![FieldChange {
                added: true,
                ..turned(&field, kind)
            }],
            rows: cells
                .map(|(row, cell)| RowChange::of(row.clone(), vec![(field.clone(), cell.clone())]))
                .collect(),
            ..TableChange::of(self.table.clone())
        };
        let tables = vec![change];
        apply(&mut self.w, Mutation::ChangeTables { tables }).unwrap();
        (field, rows)
    }

    fn change(&self, fields: Vec<FieldChange>, rows: Vec<RowChange>) -> TableChange {
        TableChange {
            fields,
            rows,
            ..TableChange::of(self.table.clone())
        }
    }
}

#[test]
fn a_change_of_whole_tables_waits_for_each_value_it_would_drop() {
    let mut desk = Desk::new(&["Mara", "Jonas", "Lena"]);
    let held = ["12", "0660", "x"].map(text);
    let (code, rows) = desk.found(FieldKind::Text, &held);
    let to_number = turned(&code, FieldKind::Number);
    let twelve = RowChange::of(rows[0].clone(), vec![(code.clone(), Cell::Number(12.0))]);
    let other = RowChange::of(rows[1].clone(), vec![(code.clone(), Cell::Number(660.0))]);

    let one = desk.change(vec![to_number.clone()], vec![twelve.clone(), other.clone()]);
    let two = [
        desk.change(vec![to_number.clone()], vec![twelve]),
        desk.change(Vec::new(), vec![other]),
    ];
    let back = [
        desk.change(vec![to_number], Vec::new()),
        desk.change(vec![turned(&code, FieldKind::Text)], Vec::new()),
    ];
    let expected = [("Jonas", "0660", "660"), ("Lena", "x", "")];
    let gone = [("Mara", "12", ""), ("Jonas", "0660", ""), ("Lena", "x", "")];
    for (tables, expected) in [
        (vec![one], &expected[..]),
        (two.into(), &expected),
        (back.into(), &gone),
    ] {
        let waiting = desk.waits(Mutation::ChangeTables { tables });
        assert_eq!(desk.cells(&code), held);
        let loss = desk.loss(&waiting);
        assert_eq!(told(&loss), expected);
        assert_eq!(
            (loss.fields[0].rows, loss.fields[0].links),
            (expected.len(), false)
        );
        assert_eq!(desk.allow(&waiting, None), Err(Error::Loses));
        desk.w
            .deny(&owner(), &Permission::Owner, &waiting.id)
            .unwrap();
    }
}

#[test]
fn a_change_of_whole_tables_that_keeps_every_value_applies_at_once() {
    let mut desk = Desk::new(&["Mara", "Jonas"]);
    let (state, rows) = desk.found(FieldKind::Text, &["Open", ""].map(text));
    let open = OptionId::new().unwrap();
    let written = vec![(state.clone(), Cell::Select(open.clone()))];
    let mut change = desk.change(
        vec![turned(&state, FieldKind::Select)],
        vec![RowChange::of(rows[0].clone(), written)],
    );
    change.options.push(NewOption {
        field: state.clone(),
        option: open.clone(),
        name: "Open".into(),
        color: 1,
    });
    let tables = vec![change];
    desk.applies(Mutation::ChangeTables { tables });
    assert_eq!(desk.cells(&state), [Cell::Select(open), Cell::Empty]);
}

#[test]
fn a_change_of_whole_tables_waits_while_it_points_links_elsewhere() {
    let mut desk = Desk::new(&["Press kit", "Beta"]);
    let (people, owners, _) = desk.owners(&["Mara"], &[&[0], &[]]);
    let places = table_in_area(&mut desk.w, &desk.area, "Places");
    let linked = |target: &BlockId| FieldChange {
        link: Some(target.clone()),
        several: true,
        found: false,
        name: "Paid by".into(),
        ..turned(&owners, FieldKind::Link)
    };
    let tables = vec![desk.change(vec![linked(&people)], Vec::new())];
    desk.applies(Mutation::ChangeTables { tables });
    let tables = vec![desk.change(vec![linked(&places)], Vec::new())];
    let waiting = desk.waits(Mutation::ChangeTables { tables });
    let loss = desk.loss(&waiting);
    assert_eq!(told(&loss), [("Press kit", "Mara", "")]);
    assert!(loss.fields[0].links);
}

#[test]
fn a_change_of_whole_tables_that_removes_a_row_waits() {
    let mut desk = Desk::new(&["Mara"]);
    let gone = desk.w.rows(&desk.table, &all()).unwrap().rows[0].id.clone();
    let mut change = desk.change(Vec::new(), Vec::new());
    change.removed.push(gone);
    let tables = vec![change];
    desk.waits(Mutation::ChangeTables { tables });
}

#[test]
fn a_change_of_whole_tables_waits_while_it_replaces_a_formula() {
    let mut desk = Desk::new(&["Mara"]);
    let price = field(
        &mut desk.w,
        &desk.table.clone(),
        "Price",
        FieldKind::Formula,
    );
    let formula = |text: &str| FieldChange {
        formula: text.into(),
        name: "Price".into(),
        ..turned(&price, FieldKind::Formula)
    };
    let tables = |change: FieldChange| vec![desk.change(vec![change], Vec::new())];
    let [first, second, away] = [
        formula("1 + 1"),
        formula("2 + 2"),
        turned(&price, FieldKind::Text),
    ]
    .map(tables);
    desk.applies(Mutation::ChangeTables { tables: first });
    for (tables, to) in [(second, "2 + 2"), (away, "")] {
        let waiting = desk.waits(Mutation::ChangeTables { tables });
        let loss = desk.loss(&waiting);
        assert!(loss.fields[0].formula);
        assert_eq!(told(&loss), [("", "1 + 1", to)]);
        desk.w
            .deny(&owner(), &Permission::Owner, &waiting.id)
            .unwrap();
    }
}
