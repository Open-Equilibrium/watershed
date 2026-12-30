use std::fmt::Write;

use liquid_core::{
    Actor, AreaId, AutomationId, AutomationSetup, BlockId, Cell, Created, FieldId, FieldKind,
    Layout, Left, Mutation, Origin, PageId, Request, RowId, Sort, Step, Tab, Template, Trigger,
    ValueChange, ViewId,
};

use crate::common::*;

const SOURCE: &str = r#"import { app } from "liquid:app";
export default app({ tables: {}, queries: {}, actions: {} });"#;

struct Kept {
    w: Workspace,
    agent: Actor,
    area: AreaId,
    page: PageId,
    table: BlockId,
    view: ViewId,
    tab: Tab,
    title: FieldId,
    place: FieldId,
    labels: FieldId,
    options: [liquid_core::OptionId; 3],
    rows: [RowId; 2],
    app: BlockId,
    automation: AutomationId,
}

impl Kept {
    fn new() -> Self {
        let (mut w, area, page) = app_workspace();
        let agent = scribe(&mut w, Template::CanEdit);
        let (app, _) = create_app(&mut w, &page, SOURCE);
        let (table, view) = table(&mut w, &page, "Costs");
        let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let place = field(&mut w, &table, "Place", FieldKind::Text);
        let labels = field(&mut w, &table, "Labels", FieldKind::Select);
        let options = ["Paid", "Late", "Shared"].map(|name| option(&mut w, &table, &labels, name));
        let several = Mutation::SetFieldSeveral {
            block: table.clone(),
            field: labels.clone(),
            several: true,
            rest: None,
        };
        apply(&mut w, several).unwrap();
        let rows = [(); 2].map(|()| row(&mut w, &table));
        set_cell(&mut w, &table, &rows[0], &title, Cell::Text("12".into()));
        set_cell(&mut w, &table, &rows[1], &place, Cell::Text("Quay".into()));
        let create = Mutation::CreateAutomation {
            setup: Box::new(notifying(&table, "Zero")),
        };
        let Created::Automation(automation) = created(&mut w, create) else {
            panic!("an Automation")
        };
        let shown = w.view(&page, &view).unwrap().unwrap();
        Self {
            tab: shown.tabs[0].clone(),
            w,
            agent,
            area,
            page,
            table,
            view,
            title,
            place,
            labels,
            options,
            rows,
            app,
            automation,
        }
    }

    fn cell(&self, field: &FieldId, value: Cell) -> Mutation {
        Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[0].clone(),
            field: field.clone(),
            value,
        }
    }

    fn changes(&self) -> Vec<(&'static str, [Mutation; 3])> {
        let names = ["One", "Two", "Three"];
        let (page, view, tab) = (&self.page, &self.view, &self.tab.id);
        let (block, app) = (&self.table, &self.app);
        let [paid, late, shared] = &self.options;
        vec![
            (
                "cell",
                names.map(|name| self.cell(&self.place, Cell::Text(name.into()))),
            ),
            (
                "row title",
                names.map(|name| self.cell(&self.title, Cell::Text(name.into()))),
            ),
            (
                "several values",
                [vec![paid, late], vec![shared], vec![late, shared]].map(|options| {
                    let options = options.into_iter().cloned().collect();
                    self.cell(&self.labels, Cell::Options(options))
                }),
            ),
            (
                "one value more",
                self.options.clone().map(|option| Mutation::ChangeValues {
                    block: block.clone(),
                    row: self.rows[0].clone(),
                    cells: Vec::new(),
                    values: vec![ValueChange {
                        field: self.labels.clone(),
                        add: Cell::Options(vec![option]),
                        remove: Cell::Empty,
                    }],
                }),
            ),
            (
                "cells together",
                names.map(|name| Mutation::SetCells {
                    block: block.clone(),
                    row: self.rows[0].clone(),
                    cells: vec![
                        (self.title.clone(), Cell::Text(name.into())),
                        (self.place.clone(), Cell::Text(name.into())),
                    ],
                }),
            ),
            (
                "Page title",
                names.map(|name| Mutation::RenamePage {
                    page: page.clone(),
                    title: name.into(),
                }),
            ),
            (
                "Table name",
                names.map(|name| Mutation::RenameDatabase {
                    block: block.clone(),
                    name: name.into(),
                }),
            ),
            (
                "field name",
                names.map(|name| Mutation::RenameField {
                    block: block.clone(),
                    field: self.title.clone(),
                    name: name.into(),
                }),
            ),
            (
                "field kind",
                [FieldKind::Number, FieldKind::Checkbox, FieldKind::Date].map(|kind| {
                    Mutation::SetFieldKind {
                        block: block.clone(),
                        field: self.title.clone(),
                        kind,
                        several: false,
                    }
                }),
            ),
            (
                "View title",
                names.map(|name| Mutation::RenameView {
                    page: page.clone(),
                    view: view.clone(),
                    title: name.into(),
                }),
            ),
            (
                "View layout",
                [Layout::Board, Layout::Calendar, Layout::Table].map(|layout| Mutation::SetTab {
                    page: page.clone(),
                    view: view.clone(),
                    tab: tab.clone(),
                    change: tab_change(|it| it.layout = Some(layout)),
                }),
            ),
            (
                "View sort",
                [
                    (&self.title, false),
                    (&self.title, true),
                    (&self.place, false),
                ]
                .map(|(field, descending)| Mutation::SetTab {
                    page: page.clone(),
                    view: view.clone(),
                    tab: tab.clone(),
                    change: tab_change(|it| {
                        it.sorts = Some(vec![Sort {
                            field: field.clone(),
                            descending,
                        }])
                    }),
                }),
            ),
            (
                "App file",
                names.map(|name| Mutation::SetAppDraftFile {
                    page: page.clone(),
                    block: app.clone(),
                    path: "note.ts".into(),
                    text: format!("export const name = \"{name}\";"),
                }),
            ),
            (
                "Automation step",
                names.map(|name| Mutation::SetAutomation {
                    automation: self.automation.clone(),
                    setup: Box::new(notifying(block, name)),
                }),
            ),
        ]
    }

    fn seen(&mut self) -> String {
        let mut seen = String::new();
        let w = &mut self.w;
        writeln!(seen, "{:?}", w.pages(&self.area).unwrap()).unwrap();
        writeln!(seen, "{:?}", w.views(&self.page, 0, usize::MAX).unwrap()).unwrap();
        writeln!(seen, "{:?}", w.database(&self.table).unwrap()).unwrap();
        for row in w.rows(&self.table, &all()).unwrap().rows {
            writeln!(seen, "{} {:?}", row.id, row.cells).unwrap();
        }
        for automation in w.automations().unwrap() {
            writeln!(seen, "{:?}", automation.setup).unwrap();
        }
        let draft = w.app_summary(&self.page, &self.app).unwrap().draft;
        writeln!(seen, "{:?}", draft.map(|draft| draft.files)).unwrap();
        seen
    }

    fn other_cell(&mut self) {
        let mutation = Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[1].clone(),
            field: self.place.clone(),
            value: Cell::Text("Harbour".into()),
        };
        let request = Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        };
        self.w.apply(request).unwrap();
    }
}

fn notifying(table: &BlockId, message: &str) -> AutomationSetup {
    AutomationSetup {
        name: "Tell".into(),
        trigger: Some(Trigger::RowAdded(table.clone())),
        outside: false,
        conditions: Vec::new(),
        steps: vec![
            Step::Notify {
                message: message.into(),
            }
            .into(),
        ],
    }
}

#[test]
fn what_replaced_an_earlier_value_goes_back_step_by_step_beside_others() {
    let kinds = Kept::new().changes().len();
    for kind in 0..kinds {
        for beside in [None, Some(0), Some(1), Some(2)] {
            let mut kept = Kept::new();
            let (name, steps) = kept.changes().swap_remove(kind);
            let told = |way: &str, at: usize| format!("{name}, {way} {at}, beside {beside:?}");
            let mut states = vec![kept.seen()];
            for (at, step) in steps.into_iter().enumerate() {
                apply(&mut kept.w, step).unwrap();
                states.push(kept.seen().replace("Harbour", "Quay"));
                if beside == Some(at) {
                    kept.other_cell();
                }
            }
            for pair in states.windows(2) {
                assert_ne!(pair[0], pair[1], "{name}");
            }
            let others = usize::from(beside.is_some());
            let mut back: Vec<_> = (0..3).rev().map(|at| ("undo", at)).collect();
            back.extend((1..4).map(|at| ("redo", at)));
            for (way, at) in back {
                let stepped = match way {
                    "undo" => kept.w.undo(&owner()),
                    _ => kept.w.redo(&owner()),
                };
                let stepped =
                    stepped.unwrap_or_else(|error| panic!("{}: {error:?}", told(way, at)));
                assert_eq!(stepped.unwrap().left, Left::default(), "{}", told(way, at));
                let seen = kept.seen();
                assert_eq!(seen.matches("Harbour").count(), others, "{}", told(way, at));
                assert_eq!(
                    seen.replace("Harbour", "Quay"),
                    states[at],
                    "{}",
                    told(way, at)
                );
            }
        }
    }
}
