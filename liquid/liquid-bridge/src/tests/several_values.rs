use super::automation::{step, when};
use super::several_rows::every;
use super::space::{Space, cell, mutation, query, written};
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
        BridgeFilter {
            field: self.labels.clone(),
            matches,
            value: Some(these(options)),
            until: None,
            moving: None,
        }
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
fn going_back_to_one_value_first_tells_what_it_drops_and_can_keep_it_as_text() {
    let sheet = labelled("several-back");
    let [export, _, safari] = &sheet.options;
    sheet.change(&sheet.rows[0], &[safari], &[]);
    let asked = query!(
        Surplus,
        block = &sheet.table,
        field = &sheet.labels,
        limit = 5
    );
    let told = sheet.space.find(asked);
    let conversion = told.conversion.unwrap();
    assert_eq!((conversion.values, conversion.fitting), (2, 1));
    let shown: Vec<_> = told.rows.iter().map(|row| &row.id).collect();
    assert_eq!(shown, [&sheet.rows[0]]);

    let made = sheet.space.make(mutation!(
        SetFieldSeveral,
        block = &sheet.table,
        field = &sheet.labels,
        text = "More labels"
    ));
    let one = written(BridgeCellKind::Select, export);
    assert_eq!(sheet.held(&sheet.rows[0]), Some(one));
    let rows = sheet.space.find(query!(Rows, block = &sheet.table)).rows;
    let kept = rows[0].cells.iter().find(|held| {
        Some(&held.field) == made.field.as_ref() && held.value.kind == BridgeCellKind::Text
    });
    assert_eq!(kept.unwrap().value.text.as_deref(), Some("Safari"));
}

#[test]
fn a_text_field_that_becomes_a_select_field_splits_its_values_when_asked() {
    let space = Space::new("several-split");
    let table = space.table("Tickets");
    let tags = space.field(&table, "Tags", BridgeFieldKind::Text);
    let row = space.row(&table);
    space.fill(
        &table,
        &row,
        &tags,
        written(BridgeCellKind::Text, "Red, Blue"),
    );
    space.make(mutation!(
        SetFieldKind,
        block = &table,
        field = &tags,
        field_kind = BridgeFieldKind::Select,
        on = true
    ));
    let database = space.find(query!(Database, block = &table)).database;
    let mut fields = database.unwrap().fields.into_iter();
    let field = fields.find(|field| field.id == tags).unwrap();
    assert!(field.several);
    let names: Vec<_> = field.options.iter().map(|option| &option.name).collect();
    assert_eq!(names, ["Red", "Blue"]);
    let rows = space.find(query!(Rows, block = &table)).rows;
    let held = rows[0].cells.iter().find(|held| held.field == tags);
    let both: Vec<_> = field.options.iter().map(|option| &option.id).collect();
    assert_eq!(held.unwrap().value, these(&both));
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
