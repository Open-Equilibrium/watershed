use liquid_core::FieldKind;

use super::automation::{step, when};
use super::several_rows::every;
use super::space::{Space, cell, filter, links_to, mutation, query, written};
use crate::api::automation::{
    BridgeCellChange, BridgeStep, BridgeStepCell, BridgeStepKind, BridgeTriggerKind,
};
use crate::api::database::{BridgeCell, BridgeCellKind, BridgeFilter, BridgeMatch};
use crate::api::several_rows::BridgeGroupsShown;

struct Labelled {
    space: Space,
    table: String,
    labels: String,
    options: [String; 3],
    rows: [String; 2],
}

fn these(options: &[&String]) -> BridgeCell {
    BridgeCell {
        options: options.iter().map(|&option| option.clone()).collect(),
        ..cell(BridgeCellKind::Options)
    }
}

fn labelled(name: &str) -> Labelled {
    let space = Space::new(name);
    let table = space.table("Tickets");
    let labels = space.field(&table, "Labels", FieldKind::Select);
    let options = ["Export", "Customer", "Safari"].map(|name| {
        let option = mutation!(AddOption, block = &table, field = &labels, text = name);
        space.make(option).option.unwrap()
    });
    let rows = [space.row(&table), space.row(&table)];
    let one = written(BridgeCellKind::Select, &options[0]);
    space.fill(&table, &rows[0], &labels, one);
    space.make(mutation!(
        SetFieldSeveral,
        block = &table,
        field = &labels,
        on = true
    ));
    Labelled {
        space,
        table,
        labels,
        options,
        rows,
    }
}

impl Labelled {
    fn change(&self, row: &str, add: &[&String], remove: &[&String]) {
        self.space.make(mutation!(
            ChangeValues,
            block = &self.table,
            row = row,
            field = &self.labels,
            cell = these(add),
            from = these(remove)
        ));
    }

    fn held(&self, row: &str) -> Option<BridgeCell> {
        let rows = self.space.find(query!(Rows, block = &self.table)).rows;
        let row = rows.into_iter().find(|shown| shown.id == row)?;
        let held = row.cells.into_iter().find(|held| held.field == self.labels);
        held.map(|held| held.value)
    }

    fn filter(&self, matches: BridgeMatch, options: &[&String]) -> BridgeFilter {
        filter(&self.labels, matches, Some(these(options)))
    }

    fn count(&self, matches: BridgeMatch, options: &[&String]) -> i64 {
        let filter = self.filter(matches, options);
        let asked = query!(Rows, block = &self.table, filters = vec![filter]);
        self.space.find(asked).count
    }
}

#[test]
fn a_select_field_takes_several_values_and_gives_each_back() {
    let sheet = labelled("several-set");
    let [export, customer, safari] = &sheet.options;
    let database = sheet.space.find(query!(Database, block = &sheet.table));
    let fields = database.database.unwrap().fields;
    let labels = fields.iter().find(|field| field.id == sheet.labels);
    assert!(labels.unwrap().several && !fields[0].several);
    assert_eq!(sheet.held(&sheet.rows[0]), Some(these(&[export])));
    sheet.change(&sheet.rows[0], &[safari, customer], &[]);
    let all = these(&[export, customer, safari]);
    assert_eq!(sheet.held(&sheet.rows[0]), Some(all));
    assert_eq!(sheet.count(BridgeMatch::AllOf, &[customer, safari]), 1);
    assert_eq!(sheet.count(BridgeMatch::NoneOf, &[customer]), 1);
    sheet.change(&sheet.rows[0], &[], &[customer]);
    let left = these(&[export, safari]);
    assert_eq!(sheet.held(&sheet.rows[0]), Some(left));

    assert_eq!(sheet.count(BridgeMatch::AnyOf, &[customer, safari]), 1);
    assert_eq!(sheet.count(BridgeMatch::AllOf, &[customer, safari]), 0);
    assert_eq!(sheet.count(BridgeMatch::NoneOf, &[customer]), 2);

    let asked = query!(
        Surplus,
        block = &sheet.table,
        field = &sheet.labels,
        limit = 5
    );
    let conversion = sheet.space.find(asked).conversion.unwrap();
    assert_eq!((conversion.values, conversion.fitting), (2, 1));
    let row = &sheet.rows[0];
    let drag = |onto: BridgeCell| {
        mutation!(
            MoveRow,
            block = &sheet.table,
            row = row,
            last = true,
            field = &sheet.labels,
            cell = onto,
            from = written(BridgeCellKind::Select, export)
        )
    };
    let none = sheet.space.apply(drag(cell(BridgeCellKind::Empty)));
    assert!(none.is_err(), "another label is left");
    let onto = written(BridgeCellKind::Select, customer);
    sheet.space.make(drag(onto));
    assert_eq!(sheet.held(row), Some(these(&[customer, safari])));

    let tags = sheet.space.field(&sheet.table, "Tags", FieldKind::Text);
    sheet.space.make(mutation!(
        SetFieldKind,
        block = &sheet.table,
        field = &tags,
        field_kind = FieldKind::Select,
        on = true
    ));
    let database = sheet.space.find(query!(Database, block = &sheet.table));
    let fields = database.database.unwrap().fields;
    assert!(fields.iter().any(|field| field.id == tags && field.several));
}

#[test]
fn remove_picked_rechecks_group_visibility_without_picking_new_rows() {
    let sheet = labelled("remove-picked");
    let [export, customer, _] = &sheet.options;
    let mut shown = every(&sheet.table);
    shown.groups.push(BridgeGroupsShown {
        shown: vec![sheet.filter(BridgeMatch::AnyOf, &[export])],
        hidden: vec![sheet.filter(BridgeMatch::AnyOf, &[customer])],
    });
    let space = &sheet.space;
    let picked = space.rows_shown(shown.clone()).unwrap();
    assert_eq!(picked, sheet.rows);
    for row in &picked {
        sheet.change(row, &[customer], &[]);
    }
    assert_eq!(
        space.rows_shown(shown.clone()).unwrap(),
        [sheet.rows[0].clone()]
    );
    let new = space.row(&sheet.table);
    let done = space
        .remove_picked(sheet.table.clone(), picked, shown, vec![])
        .unwrap();
    assert_eq!((done.applied.is_some(), done.left_out), (true, 1));
    let left = space.rows_shown(every(&sheet.table)).unwrap();
    assert_eq!(left, [sheet.rows[1].clone(), new]);
    assert_eq!(sheet.held(&sheet.rows[1]), Some(these(&[customer])));
}

#[test]
fn saving_again_keeps_links_changes_of_labels_and_row_templates() {
    let sheet = labelled("saved-steps");
    let (space, table) = (&sheet.space, &sheet.table);
    let trips = space.table("Trips");
    let trip = space.linked_field(table, "Trip", &trips);
    let amount = space.field(table, "Amount", FieldKind::Number);
    let lisbon = links_to(&space.row(&trips));
    let set = BridgeStep {
        field: Some(trip.clone()),
        value: Some(lisbon.clone()),
        ..step(BridgeStepKind::Set)
    };
    let add = BridgeStep {
        table: Some(table.clone()),
        cells: vec![BridgeStepCell {
            field: trip,
            value: Some(lisbon),
            from: None,
            from_row: false,
            change: BridgeCellChange::Set,
        }],
        ..step(BridgeStepKind::AddRow)
    };
    let [export, customer, _] = &sheet.options;
    let change = BridgeStep {
        field: Some(sheet.labels.clone()),
        value: Some(these(&[customer])),
        remove: Some(these(&[export])),
        ..step(BridgeStepKind::Change)
    };
    let saved = mutation!(DuplicatePage, page = &space.page, on = true);
    let fill = BridgeStep {
        template: space.make(saved).page,
        area: Some(space.area.clone()),
        row: true,
        ..step(BridgeStepKind::CreatePage)
    };
    let changed = BridgeTriggerKind::FieldChanged;
    let added = BridgeTriggerKind::RowAdded;
    for setup in [
        when(changed, table, Some(&amount), vec![set, add]),
        when(added, table, None, vec![change, fill]),
    ] {
        let create = mutation!(CreateAutomation, automation_setup = setup.clone());
        let id = space.make(create).automation.unwrap();
        let read = || space.find(query!(Automations)).automations.remove(0).setup;
        let mut renamed = read();
        assert_eq!(renamed, setup);
        renamed.name = "Renamed".into();
        space.make(mutation!(
            SetAutomation,
            automation = &id,
            automation_setup = renamed.clone()
        ));
        assert_eq!(read(), renamed);
        space.make(mutation!(RemoveAutomation, automation = &id));
    }
}
