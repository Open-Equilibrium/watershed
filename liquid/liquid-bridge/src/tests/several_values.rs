use super::automation::{step, when};
use super::several_rows::every;
use super::space::{Space, cell, filter, mutation, query, written};
use crate::api::automation::{BridgeStep, BridgeStepKind, BridgeTriggerKind};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeFilter, BridgeMatch,
};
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
    let labels = space.field(&table, "Labels", BridgeFieldKind::Select);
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
    let tags = sheet
        .space
        .field(&sheet.table, "Tags", BridgeFieldKind::Text);
    sheet.space.make(mutation!(
        SetFieldKind,
        block = &sheet.table,
        field = &tags,
        field_kind = BridgeFieldKind::Select,
        on = true
    ));
    let database = sheet.space.find(query!(Database, block = &sheet.table));
    let fields = database.database.unwrap().fields;
    assert!(fields.iter().any(|field| field.id == tags && field.several));
}

#[test]
fn a_card_dragged_between_columns_changes_only_that_value() {
    let sheet = labelled("several-drag");
    let [export, customer, safari] = &sheet.options;
    let row = &sheet.rows[0];
    sheet.change(row, &[safari], &[]);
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
}

#[test]
fn an_automation_adds_and_removes_values_as_it_was_set() {
    let sheet = labelled("several-automation");
    let [export, customer, _] = &sheet.options;
    let change = BridgeStep {
        field: Some(sheet.labels.clone()),
        value: Some(these(&[customer])),
        remove: Some(these(&[export])),
        ..step(BridgeStepKind::Change)
    };
    let setup = when(
        BridgeTriggerKind::RowAdded,
        &sheet.table,
        None,
        vec![change],
    );
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    sheet.space.make(create);
    let read = sheet.space.find(query!(Automations)).automations.remove(0);
    assert_eq!(read.setup.steps, setup.steps);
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
        .remove_picked(sheet.table.clone(), picked, shown)
        .unwrap();
    assert_eq!((done.applied.is_some(), done.left_out), (true, 1));
    let left = space.rows_shown(every(&sheet.table)).unwrap();
    assert_eq!(left, [sheet.rows[1].clone(), new]);
    assert_eq!(sheet.held(&sheet.rows[1]), Some(these(&[customer])));
}
