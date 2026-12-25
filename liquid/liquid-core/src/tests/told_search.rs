use serde_json::json;

use super::{Flaky, add_text, apply, commands, created, fresh, new_page, read};
use crate::proposal::Staged;
use crate::workspace::Written;
use crate::{
    Actor, Answer, Asking, AutomationSetup, BlockId, Cell, CellChange, CellFill, CellInput,
    CellRange, ChangeRows, Clipboard, Copied, CopiedPart, Created, Error, FieldId, FieldKind,
    FieldMove, Fill, ImportChoices, ImportedFile, Mutation, OptionId, Origin, OutsideState, PageId,
    Paste, PasteTarget, Pasted, Permission, PersonId, Place, RangeRow, RangeTable, Region, RowId,
    SheetChoices, Step, TableImport, Trigger, Unsure, ValueChange, Workspace,
};

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn text(text: &str) -> Cell {
    Cell::Text(text.into())
}

fn region() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    }
}

struct Board {
    w: Workspace<Flaky>,
    page: PageId,
    table: BlockId,
    name: FieldId,
    labels: FieldId,
    level: FieldId,
    options: [OptionId; 2],
    levels: [OptionId; 2],
    rows: [RowId; 2],
}

impl Board {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let table = commands::table_on(&mut w, &page, "Tickets");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let labels = field(&mut w, &table, "Labels", FieldKind::Select);
        let level = field(&mut w, &table, "Level", FieldKind::Select);
        let options = ["Export", "Safari"].map(|name| option(&mut w, &table, &labels, name));
        let levels = ["High", "Low"].map(|name| option(&mut w, &table, &level, name));
        let several = Mutation::SetFieldSeveral {
            block: table.clone(),
            field: labels.clone(),
            several: true,
            rest: None,
        };
        apply(&mut w, several).unwrap();
        let rows = [("Login", 0), ("Upload", 1)].map(|(title, label)| {
            let cells = vec![
                (name.clone(), text(title)),
                (labels.clone(), Cell::Options(vec![options[label].clone()])),
            ];
            added(&mut w, &table, cells)
        });
        let deals = commands::table_on(&mut w, &page, "Deals");
        let link = field(&mut w, &deals, "Ticket", FieldKind::Link);
        let to = Mutation::SetFieldLink {
            block: deals.clone(),
            field: link.clone(),
            table: Some(table.clone()),
        };
        apply(&mut w, to).unwrap();
        added(&mut w, &deals, vec![(link, Cell::Links(rows.to_vec()))]);
        Self {
            w,
            page,
            table,
            name,
            labels,
            level,
            options,
            levels,
            rows,
        }
    }

    fn apply(&mut self, mutation: Mutation) {
        apply(&mut self.w, mutation).unwrap();
    }

    fn swapped(&self) -> ValueChange {
        let [export, safari] = self.options.clone();
        ValueChange {
            field: self.labels.clone(),
            add: Cell::Options(vec![safari]),
            remove: Cell::Options(vec![export]),
        }
    }

    fn both(&self, title: &str) -> Vec<(FieldId, Cell)> {
        let label = Cell::Options(vec![self.options[1].clone()]);
        vec![
            (self.name.clone(), text(title)),
            (self.labels.clone(), label),
        ]
    }

    fn range(&self, field: &FieldId, row: usize) -> CellRange {
        CellRange {
            tables: vec![RangeTable {
                table: self.table.clone(),
                fields: vec![Some(field.clone())],
            }],
            rows: vec![RangeRow {
                table: 0,
                row: self.rows[row].clone(),
            }],
        }
    }

    fn runs(&mut self, step: Step) {
        let button = field(&mut self.w, &self.table, "Go", FieldKind::Button);
        let setup = AutomationSetup {
            name: "Triage".into(),
            trigger: Some(Trigger::Clicked(self.table.clone(), button.clone())),
            conditions: Vec::new(),
            steps: vec![step.into()],
            outside: false,
        };
        let create = Mutation::CreateAutomation {
            setup: Box::new(setup),
        };
        let Created::Automation(automation) = created(&mut self.w, create) else {
            panic!("an Automation")
        };
        let on = Mutation::SetAutomationOn {
            automation,
            on: true,
        };
        assert!(matches!(
            apply(&mut self.w, on),
            Ok(_) | Err(Error::NoChange)
        ));
        let ran = self.w.press(&owner(), &self.table, &self.rows[0], &button);
        for ran in ran.unwrap() {
            ran.outcome.unwrap();
        }
    }
}

fn field(w: &mut Workspace<Flaky>, table: &BlockId, name: &str, kind: FieldKind) -> FieldId {
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: name.into(),
        kind,
    };
    let Created::Field(field) = created(w, add) else {
        panic!("a field")
    };
    field
}

fn option(w: &mut Workspace<Flaky>, table: &BlockId, field: &FieldId, name: &str) -> OptionId {
    let add = Mutation::AddOption {
        block: table.clone(),
        field: field.clone(),
        name: name.into(),
        color: 0,
    };
    let Created::Option(option) = created(w, add) else {
        panic!("an option")
    };
    option
}

fn added(w: &mut Workspace<Flaky>, table: &BlockId, cells: Vec<(FieldId, Cell)>) -> RowId {
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells,
    };
    let Created::Row(row) = created(w, add) else {
        panic!("a row")
    };
    row
}

type Way = (&'static str, fn(&mut Board));

const WAYS: [Way; 21] = [
    ("a cell", |b| {
        b.apply(Mutation::SetCell {
            block: b.table.clone(),
            row: b.rows[0].clone(),
            field: b.name.clone(),
            value: text("Sign in"),
        });
    }),
    ("cells of a row", |b| {
        b.apply(Mutation::SetCells {
            block: b.table.clone(),
            row: b.rows[0].clone(),
            cells: b.both("Sign in"),
        });
    }),
    ("cells of rows", |b| {
        b.apply(Mutation::SetRows {
            block: b.table.clone(),
            sets: vec![(b.rows.to_vec(), b.both("Sign in"))],
        });
    }),
    ("a new row", |b| {
        let cells = b.both("Print");
        added(&mut b.w, &b.table, cells);
    }),
    ("new rows", |b| {
        b.apply(Mutation::AddRows {
            block: b.table.clone(),
            rows: vec![b.both("Print"), b.both("Scan")],
        });
    }),
    ("one of several values", |b| {
        b.apply(Mutation::ChangeValues {
            block: b.table.clone(),
            row: b.rows[0].clone(),
            cells: Vec::new(),
            values: vec![b.swapped()],
        });
    }),
    ("a row dragged into a group", |b| {
        b.apply(Mutation::MoveRow {
            block: b.table.clone(),
            row: b.rows[0].clone(),
            place: Place::Last,
            group: Some((b.level.clone(), Cell::Select(b.levels[0].clone()))),
            from: None,
            sub: None,
        });
    }),
    ("rows moved to another Table", |b| {
        let to = commands::table_on(&mut b.w, &b.page, "Done");
        b.apply(Mutation::MoveRows {
            from: b.table.clone(),
            rows: vec![b.rows[0].clone()],
            to,
            fields: vec![
                (b.labels.clone(), FieldMove::Add),
                (b.level.clone(), FieldMove::LeaveOut),
            ],
            apart: false,
        });
    }),
    ("a removed row", |b| {
        b.apply(Mutation::RemoveRow {
            block: b.table.clone(),
            row: b.rows[0].clone(),
        });
    }),
    ("a row let in from outside", |b| {
        let cells = [(b.name.clone(), text("Print"))];
        let (row, _) = b.w.receive_row(&b.table, &cells).unwrap();
        b.apply(Mutation::SetOutsideRow {
            block: b.table.clone(),
            row,
            state: OutsideState::LetThrough,
            left_out: Vec::new(),
        });
    }),
    ("pasted cells", |b| {
        let paste = Paste {
            clipboard: Clipboard {
                text: Some("Sign in".into()),
                ..Clipboard::default()
            },
            target: PasteTarget {
                range: b.range(&b.name, 0),
                height: 1,
                width: 1,
                grows: false,
                fill: Vec::new(),
            },
            region: region(),
            answers: None,
        };
        let pasted = b.w.paste_cells(owner(), Origin::Ui, &paste).unwrap();
        assert!(matches!(pasted, Pasted::Written(_)));
    }),
    ("cells filled down", |b| {
        let fill = CellFill {
            from: b.range(&b.labels, 0),
            onto: b.range(&b.labels, 1).rows,
            added: 0,
            up: false,
            repeat: false,
            values: Vec::new(),
        };
        b.w.fill_cells(owner(), Origin::Ui, &fill, &region(), None)
            .unwrap();
    }),
    ("an imported file", |b| {
        let file = ImportedFile {
            name: "more.csv".into(),
            bytes: b"Name,Level\nPrint,High\n".to_vec(),
        };
        let mut import = TableImport::of(vec![file]).unwrap();
        let sheet = SheetChoices {
            into: Some(b.table.clone()),
            ..SheetChoices::default()
        };
        let choices = ImportChoices {
            sheets: vec![sheet],
            starts: false,
        };
        let checked = b.w.check_import(&mut import, None, &choices, &region());
        let checked = checked.unwrap().digest;
        let (by, how) = ((owner(), Origin::Ui), (None, &choices));
        b.w.import_tables(by, &mut import, how, (&region(), &checked), None)
            .unwrap();
    }),
    ("a command", |b| {
        let set = json!({
            "table": b.table.to_string(),
            "rows": [b.rows[0].to_string()],
            "set": ["Name=Sign in"],
        });
        b.w.cli(owner(), "row set", set).unwrap();
    }),
    ("an App", |b| {
        let steps = [
            Mutation::SetCells {
                block: b.table.clone(),
                row: b.rows[1].clone(),
                cells: b.both("Sign in"),
            },
            Mutation::ChangeValues {
                block: b.table.clone(),
                row: b.rows[0].clone(),
                cells: Vec::new(),
                values: vec![b.swapped()],
            },
        ];
        let (app, steps) = (b.table.clone(), steps.map(Staged::of));
        let run = (app, "sort".into());
        let by = (owner(), &owner(), &Permission::Owner);
        b.w.approve_run(by.0, by.1, by.2, &run, &steps, Written::default())
            .unwrap();
    }),
    ("an Automation that sets a cell", |b| {
        b.runs(Step::Set {
            field: b.name.clone(),
            value: text("Sign in"),
        });
    }),
    ("an Automation that adds and removes values", |b| {
        let ValueChange { field, add, remove } = b.swapped();
        b.runs(Step::Change { field, add, remove });
    }),
    ("an Automation that adds a row", |b| {
        let value = CellInput::Trigger(b.name.clone());
        b.runs(Step::AddRow {
            table: b.table.clone(),
            cells: vec![(b.name.clone(), value)],
        });
    }),
    ("an Automation that changes rows", |b| {
        let value = CellInput::Value(text("Sign in"));
        b.runs(Step::ChangeRows(Box::new(ChangeRows {
            table: b.table.clone(),
            filters: Vec::new(),
            cells: vec![(b.name.clone(), CellChange::Set(value))],
        })));
    }),
    ("an Automation that makes a Page", |b| {
        let (area, plan) = new_page(&mut b.w);
        let plans = commands::table_on(&mut b.w, &plan, "Plans");
        let title = b.w.database(&plans).unwrap().unwrap().fields[0].id.clone();
        added(&mut b.w, &plans, vec![(title, text("Kickoff"))]);
        add_text(&mut b.w, &plan, None, "Agenda");
        let with = Copied {
            tables: vec![CopiedPart {
                part: plans,
                rows: true,
            }],
            ..Copied::default()
        };
        let template = Mutation::DuplicatePage {
            id: None,
            page: plan,
            template: true,
            with,
        };
        let Created::Page(template) = created(&mut b.w, template) else {
            panic!("a Page")
        };
        b.runs(Step::CreatePage {
            template,
            area,
            parent: None,
            title: Some(b.name.clone()),
            row: false,
        });
    }),
    ("an Automation that fills a field in", |b| {
        b.runs(Step::Fill(Box::new(Fill {
            read: vec![b.name.clone()],
            fill: vec![b.level.clone()],
            instruction: "High when customers wait".into(),
            like: 0,
            unsure: Unsure::default(),
        })));
        let asks = b.w.asks().unwrap().into_iter().map(|run| run.id);
        let asks: Vec<_> = asks.collect();
        b.w.confirm_asks(&asks, &[]).unwrap();
        let Asking::Ask(question, _) = b.w.ask(&asks[0]).unwrap() else {
            panic!("a question")
        };
        let answer = Answer {
            percents: vec![90, 10],
            unsure: None,
        };
        let ran = b.w.answer(&asks[0], question, &[answer]).unwrap();
        ran.unwrap().outcome.unwrap();
    }),
];

#[test]
fn every_way_to_write_a_row_tells_the_search_as_a_fresh_index_finds_it() {
    let mut stale = Vec::new();
    for (way, write) in WAYS {
        let mut b = Board::new();
        let before = b.w.store.inner.index_entries();
        write(&mut b);
        if b.w.store.inner.index_entries() == before {
            stale.push(format!("{way}, the search heard nothing"));
        }
        let mut agrees = |b: &mut Board, now: &str| {
            if read(&mut b.w) != read(&mut fresh(&mut b.w)) {
                stale.push(format!("{way}, {now}"));
            }
        };
        agrees(&mut b, "written");
        b.w.undo(&owner()).unwrap().unwrap();
        agrees(&mut b, "undone");
        b.w.redo(&owner()).unwrap().unwrap();
        agrees(&mut b, "redone");
    }
    assert_eq!(stale, Vec::<String>::new());
}
