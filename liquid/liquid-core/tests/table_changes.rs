#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, AutomationSetup, BlockId, Capability, Cell, Created, Error, FieldChange, FieldId,
    FieldKind, Found, Mutation, NewOption, NumberFormat, NumberStyle, Operation, OptionId,
    Permission, RowChange, RowCount, RowId, Sensitive, Step, TableChange, Target, Trigger,
};

struct Sheet {
    w: Workspace,
    area: AreaId,
    table: BlockId,
    name: FieldId,
    amount: FieldId,
    status: FieldId,
    rows: Vec<RowId>,
}

fn sheet() -> Sheet {
    let mut w = workspace();
    let area = area(&mut w, "Private");
    let table = table_in_area(&mut w, &area, "Invoices");
    let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    let status = field(&mut w, &table, "Status", FieldKind::Select);
    option(&mut w, &table, &status, "Open");
    let rows = ["Aster", "Lopez"].map(|text| {
        let added = row(&mut w, &table);
        set_cell(&mut w, &table, &added, &name, Cell::Text(text.into()));
        added
    });
    Sheet {
        w,
        area,
        table,
        name,
        amount,
        status,
        rows: rows.into(),
    }
}

fn cells(row: &RowId, cells: Vec<(&FieldId, Cell)>) -> RowChange {
    RowChange {
        row: row.clone(),
        added: false,
        cells: cells
            .into_iter()
            .map(|(it, cell)| (it.clone(), cell))
            .collect(),
    }
}

fn text(text: &str) -> Cell {
    Cell::Text(text.into())
}

impl Sheet {
    fn change(&self) -> TableChange {
        TableChange::of(self.table.clone())
    }

    fn apply(&mut self, change: TableChange) -> Result<(), Error> {
        let tables = vec![change];
        apply(&mut self.w, Mutation::ChangeTables { tables }).map(|_| ())
    }

    fn pasted(&self) -> (TableChange, FieldId, OptionId, RowId) {
        let (note, paid, third) = (
            FieldId::new().unwrap(),
            OptionId::new().unwrap(),
            RowId::new().unwrap(),
        );
        let change = TableChange {
            fields: vec![FieldChange {
                field: note.clone(),
                added: true,
                name: "Share".into(),
                kind: FieldKind::Number,
                several: false,
                format: NumberFormat {
                    style: NumberStyle::Percent,
                    ..NumberFormat::default()
                },
                link: None,
                formula: String::new(),
                found: false,
            }],
            options: vec![NewOption {
                field: self.status.clone(),
                option: paid.clone(),
                name: "Paid".into(),
                color: 1,
            }],
            rows: vec![
                cells(
                    &self.rows[1],
                    vec![
                        (&self.amount, Cell::Number(5.0)),
                        (&self.status, Cell::Select(paid.clone())),
                        (&note, Cell::Number(0.5)),
                    ],
                ),
                RowChange {
                    added: true,
                    ..cells(&third, vec![(&self.name, text("Nordwind"))])
                },
            ],
            ..self.change()
        };
        (change, note, paid, third)
    }

    fn shown(&mut self) -> Vec<(String, Vec<Cell>)> {
        let fields = self.w.database(&self.table).unwrap().unwrap().fields;
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        rows.iter()
            .map(|row| {
                let shown = |field: &FieldId| row.cell(field).cloned().unwrap_or(Cell::Empty);
                let cells = fields.iter().map(|field| shown(&field.id));
                (row.id.to_string(), cells.collect())
            })
            .collect()
    }
}

#[test]
fn one_change_writes_fields_options_and_rows_and_one_undo_takes_all_of_it_back() {
    let mut s = sheet();
    let before = (s.shown(), s.w.database(&s.table).unwrap());
    let (change, note, paid, third) = s.pasted();
    s.apply(change).unwrap();
    let database = s.w.database(&s.table).unwrap().unwrap();
    let share = database.fields.last().unwrap();
    assert_eq!((&share.id, share.name.as_str()), (&note, "Share"));
    assert_eq!(share.format.style, NumberStyle::Percent);
    let options = &database.fields[2].options;
    assert_eq!((&options[1].id, options[1].name.as_str()), (&paid, "Paid"));
    let empty = Cell::Empty;
    let shown = vec![
        (
            s.rows[0].to_string(),
            vec![text("Aster"), empty.clone(), empty.clone(), empty.clone()],
        ),
        (
            s.rows[1].to_string(),
            vec![
                text("Lopez"),
                Cell::Number(5.0),
                Cell::Select(paid),
                Cell::Number(0.5),
            ],
        ),
        (
            third.to_string(),
            vec![text("Nordwind"), empty.clone(), empty.clone(), empty],
        ),
    ];
    let after = (shown, Some(database));
    assert_eq!((s.shown(), s.w.database(&s.table).unwrap()), after);
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!((s.shown(), s.w.database(&s.table).unwrap()), before);
    s.w.redo(&owner()).unwrap().unwrap();
    assert_eq!((s.shown(), s.w.database(&s.table).unwrap()), after);
}

#[test]
fn a_change_with_one_wrong_part_writes_nothing() {
    let mut s = sheet();
    let gone = RowId::new().unwrap();
    let known = s.rows[0].clone();
    let wrong = [
        (
            cells(&s.rows[0], vec![(&s.amount, text("ca. 300"))]),
            Error::WrongKind,
        ),
        (cells(&gone, vec![(&s.name, text("a"))]), Error::NotFound),
        (
            RowChange {
                added: true,
                ..cells(&known, vec![])
            },
            Error::Refused("That id is already in use.".into()),
        ),
    ];
    for (row, error) in wrong {
        let before = (s.shown(), s.w.database(&s.table).unwrap());
        let (mut change, ..) = s.pasted();
        change.rows.push(row);
        assert_eq!(s.apply(change), Err(error));
        assert_eq!((s.shown(), s.w.database(&s.table).unwrap()), before);
    }
    let (change, ..) = s.pasted();
    s.apply(change.clone()).unwrap();
    assert_eq!(
        s.apply(change),
        Err(Error::Refused("That id is already in use.".into()))
    );
}

#[test]
fn rows_leave_together_and_come_back_together() {
    let mut s = sheet();
    let before = s.shown();
    let removed = s.rows.clone();
    s.apply(TableChange {
        removed,
        ..s.change()
    })
    .unwrap();
    assert!(s.shown().is_empty());
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.shown(), before);
}

#[test]
fn history_counts_the_rows_and_keeps_no_copy_of_their_values() {
    let mut s = sheet();
    let (change, ..) = s.pasted();
    s.apply(change).unwrap();
    let entry = entries(&mut s.w).remove(0);
    assert_eq!(entry.title, "Changed 1 row, added 1 of “Invoices”");
    let action = s.w.history(None, 1).unwrap().remove(0);
    let Operation::Mutation(Mutation::ChangeTables { tables }) = &action.operation else {
        panic!("{action:?}")
    };
    assert!(tables[0].rows.is_empty());
    let count = RowCount {
        added: 1,
        changed: 1,
        removed: 0,
    };
    assert_eq!(tables[0].counted(), count);
}

#[test]
fn search_finds_added_rows_and_rows_that_link_to_a_renamed_one() {
    let mut s = sheet();
    let orders = table_in_area(&mut s.w, &s.area.clone(), "Orders");
    let customer = field(&mut s.w, &orders, "Customer", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: orders.clone(),
        field: customer.clone(),
        table: Some(s.table.clone()),
    };
    apply(&mut s.w, link).unwrap();
    let order = row(&mut s.w, &orders);
    let linked = Cell::Links(vec![s.rows[0].clone()]);
    set_cell(&mut s.w, &orders, &order, &customer, linked);
    let (mut change, .., third) = s.pasted();
    let renamed = cells(&s.rows[0], vec![(&s.name, text("Fjord"))]);
    change.rows.push(renamed);
    s.apply(change).unwrap();
    let mut found = |words: &str| {
        let hits = s.w.search(words, Found::Row, 10).unwrap();
        let mut ids: Vec<_> = hits.into_iter().map(|hit| hit.id).collect();
        ids.sort();
        ids
    };
    assert_eq!(found("Nordwind"), [format!("{}/{third}", s.table)]);
    let mut both = [
        format!("{}/{}", s.table, s.rows[0]),
        format!("{orders}/{order}"),
    ];
    both.sort();
    assert_eq!(found("Fjord"), both);
    assert!(found("Aster").is_empty());
}

#[test]
fn every_row_of_a_change_starts_the_automations_it_would_start_alone() {
    let mut s = sheet();
    let rule = |name: &str, trigger| AutomationSetup {
        name: name.into(),
        trigger: Some(trigger),
        conditions: Vec::new(),
        steps: vec![
            Step::Notify {
                message: "Changed".into(),
            }
            .into(),
        ],
    };
    let triggers = [
        ("Added", Trigger::RowAdded(s.table.clone())),
        (
            "Amount",
            Trigger::FieldChanged(s.table.clone(), s.amount.clone()),
        ),
    ];
    for (name, trigger) in triggers {
        let setup = Box::new(rule(name, trigger));
        apply(&mut s.w, Mutation::CreateAutomation { setup }).unwrap();
    }
    let (mut change, ..) = s.pasted();
    let more = cells(&s.rows[0], vec![(&s.amount, Cell::Number(1.0))]);
    change.rows.push(more);
    let tables = vec![change];
    let ran = apply(&mut s.w, Mutation::ChangeTables { tables })
        .unwrap()
        .ran;
    let mut names: Vec<_> = ran.iter().map(|ran| ran.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Added", "Amount", "Amount"]);
}

#[test]
fn a_change_is_approved_only_with_the_right_on_every_table_it_writes() {
    let mut s = sheet();
    let area = s.area.clone();
    let page = page(&mut s.w, &area, "Board");
    let shown = Mutation::AddDatabaseBlock {
        page: page.clone(),
        after: None,
        name: "Other".into(),
        layout: liquid_core::Layout::Table,
        id: None,
    };
    let Created::Block { block: other, view } = created(&mut s.w, shown) else {
        panic!("a Table")
    };
    let joined = Mutation::SetViewTables {
        page: page.clone(),
        view: view.clone(),
        tables: vec![other.clone(), s.table.clone()],
    };
    apply(&mut s.w, joined).unwrap();
    let suggests = liquid_core::Grant {
        target: Target::Area(area),
        allows: SUGGEST,
    };
    let suggests = role(&mut s.w, vec![suggests], Vec::new());
    allow_role(&mut s.w, suggests);
    let profile = liquid_core::AgentProfileId::new("scribe");
    let actor = s.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
    let actor = actor.unwrap();
    let row = |table: &BlockId| TableChange {
        rows: vec![RowChange {
            row: RowId::new().unwrap(),
            added: true,
            cells: Vec::new(),
        }],
        ..TableChange::of(table.clone())
    };
    let changes = [
        Mutation::ChangeTables {
            tables: vec![row(&s.table), row(&other)],
        },
        Mutation::AddViewRow {
            page: page.clone(),
            view,
            block: other.clone(),
            place: liquid_core::Place::Last,
            cells: Vec::new(),
        },
    ];
    let approves = |target| liquid_core::Grant {
        target,
        allows: liquid_core::Allows {
            approve: true,
            ..READ
        },
    };
    let own = [Target::Table(s.table.clone()), Target::Page(page)];
    let own: Vec<_> = own.map(approves).into();
    let mut both = own.clone();
    both.push(approves(Target::Table(other.clone())));
    let [own, both] = [own, both]
        .map(|grants| Permission::Role(role(&mut s.w, grants, vec![Sensitive::Deletion])));
    for mutation in changes {
        s.w.apply(liquid_core::Request {
            actor: actor.clone(),
            origin: liquid_core::Origin::Cli,
            mutation: mutation.clone(),
        })
        .unwrap();
        let proposal = s.w.proposals().unwrap().remove(0).id;
        for refused in [
            s.w.approve(&owner(), &own, &proposal),
            s.w.deny(&owner(), &own, &proposal),
        ] {
            assert!(
                matches!(
                    &refused,
                    Err(Error::Denied {
                        capability: Capability::Approve,
                        ..
                    })
                ),
                "{mutation:?}: {refused:?}"
            );
        }
        s.w.approve(&owner(), &both, &proposal).unwrap();
    }
}

#[test]
fn a_role_decides_a_change_as_it_decides_a_single_cell() {
    let allowed = |target, allows| liquid_core::Grant { target, allows };
    let mut s = sheet();
    let other = table_in_area(&mut s.w, &s.area.clone(), "Other");
    let grants = vec![
        allowed(Target::Table(s.table.clone()), SUGGEST),
        allowed(Target::Table(other.clone()), READ),
    ];
    let narrow = Permission::Role(role(&mut s.w, grants, vec![Sensitive::Deletion]));
    let actor = {
        let Permission::Role(role) = &narrow else {
            unreachable!()
        };
        allow_role(&mut s.w, role.clone());
        let profile = liquid_core::AgentProfileId::new("scribe");
        s.w.agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap()
    };
    let before = s.shown();
    let (change, ..) = s.pasted();
    let mut ask = |tables: Vec<TableChange>| {
        s.w.apply(liquid_core::Request {
            actor: actor.clone(),
            origin: liquid_core::Origin::Cli,
            mutation: Mutation::ChangeTables { tables },
        })
    };
    ask(vec![change.clone()]).unwrap();
    let denied = ask(vec![change, TableChange::of(other)]);
    assert!(
        matches!(&denied, Err(Error::Denied { capability: Capability::Apply, table }) if table == "Other"),
        "{denied:?}"
    );
    assert_eq!(s.shown(), before);
    let proposals = s.w.proposals().unwrap();
    assert_eq!(proposals.len(), 1);
    s.w.approve(&owner(), &Permission::Owner, &proposals[0].id)
        .unwrap();
    assert_eq!(s.shown().len(), 3);
}
