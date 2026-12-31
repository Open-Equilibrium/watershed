use super::changes::{cell_change, letters, new_field, new_row};
use super::typing::typed_on;
use super::{Flaky, add_text, apply, commands, created, row_query, started, text_of};
use crate::{
    ActionId, Actor, Answer, AutomationSetup, BlockId, Cell, Decided, FieldId, FieldKind, Fill,
    FillLimit, Mutation, OptionId, PageId, PersonId, RowId, SectionEdit, Step, Trigger, Work,
    Workspace, clock,
};

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

struct Tickets {
    table: BlockId,
    name: FieldId,
    priority: FieldId,
    points: FieldId,
    high: OptionId,
    row: RowId,
}

impl Tickets {
    fn new(w: &mut Workspace<Flaky>, page: &PageId, title: &str) -> Self {
        let table = commands::table_on(w, page, title);
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let mut field = |name: &str, kind| {
            let add = new_field(&table, name, kind);
            id_of!(Field, created(w, add))
        };
        let (priority, points) = (
            field("Priority", FieldKind::Select),
            field("Points", FieldKind::Number),
        );
        let [high, _] = ["High", "Low"].map(|name| {
            let add = Mutation::AddOption {
                block: table.clone(),
                field: priority.clone(),
                name: name.into(),
                color: 0,
            };
            id_of!(Option, created(w, add))
        });
        let row = id_of!(Row, created(w, new_row(&table, Vec::new())));
        let fill = Step::Fill(Box::new(Fill {
            read: vec![name.clone()],
            fill: vec![priority.clone()],
            instruction: "High when customers wait".into(),
            like: 0,
            unsure: FillLimit::Below60,
        }));
        let set = Step::Set {
            field: points.clone(),
            value: Cell::Number(5.),
        };
        let setup = AutomationSetup {
            name: title.into(),
            trigger: Some(Trigger::FieldChanged(table.clone(), name.clone())),
            conditions: Vec::new(),
            steps: vec![fill.into(), set.into()],
            outside: false,
        };
        let create = Mutation::CreateAutomation {
            setup: Box::new(setup),
        };
        let automation = id_of!(Automation, created(w, create));
        let on = Mutation::SetAutomationOn {
            automation,
            on: true,
        };
        apply(w, on).unwrap();
        Self {
            table,
            name,
            priority,
            points,
            high,
            row,
        }
    }

    fn rename(&self, w: &mut Workspace<Flaky>, to: &str) {
        let set = cell_change(&self.table, &self.row, &self.name, Cell::Text(to.into()));
        apply(w, set).unwrap();
        let asks = w.asks().unwrap().into_iter().map(|run| run.id);
        w.confirm_asks(&asks.collect::<Vec<_>>(), &[]).unwrap();
    }

    fn cell(&self, w: &mut Workspace<Flaky>, field: &FieldId) -> Cell {
        let rows = w.rows(&self.table, &row_query()).unwrap().rows;
        let cells = &rows[0].cells;
        let cell = cells.iter().find(|(known, _)| known == field);
        cell.map_or(Cell::Empty, |(_, cell)| cell.clone())
    }

    fn filled(&self, w: &mut Workspace<Flaky>) -> bool {
        let priority = self.cell(w, &self.priority);
        assert!([Cell::Empty, Cell::Select(self.high.clone())].contains(&priority));
        let points = self.cell(w, &self.points);
        assert_eq!(points == Cell::Number(5.), priority != Cell::Empty);
        priority != Cell::Empty
    }
}

struct Keys {
    place: (PageId, BlockId),
    text: String,
    now: i64,
}

impl Keys {
    fn new(place: (PageId, BlockId)) -> Self {
        Self {
            place,
            text: String::new(),
            now: clock::now_ms(),
        }
    }

    fn press(&mut self, w: &mut Workspace<Flaky>, keys: &str) -> ActionId {
        let mut last = None;
        for key in keys.chars() {
            self.now += 10;
            let edit = letters(1 + self.text.len(), 0, &key.to_string());
            let typed = w.type_at(typed_on(self.place.clone(), edit), self.now);
            last = Some(typed.unwrap().action);
            self.text.push(key);
        }
        last.unwrap()
    }

    fn check(&self, w: &mut Workspace<Flaky>) {
        let (page, block) = &self.place;
        let shown = text_of(w, page, block).unwrap();
        assert!(shown.starts_with(&self.text), "{shown} for {}", self.text);
    }
}

fn high() -> [Answer; 1] {
    [Answer {
        percents: vec![90, 10],
        unsure: None,
    }]
}

fn work(w: &mut Workspace<Flaky>) -> Option<Decided> {
    match w.next_work(true).unwrap() {
        Work::Decide(task, ask) => Some(w.decided(&task, &ask, &high()).unwrap()),
        _ => None,
    }
}

#[test]
fn a_run_that_fills_a_row_loses_no_key_typed_on_its_page_and_moves_no_undo_step() {
    let (mut w, _, home) = started::<Flaky>();
    let tickets = Tickets::new(&mut w, &home, "Tickets");
    let page = w.row_page(&tickets.table, &tickets.row).unwrap();
    let (block, _) = add_text(&mut w, &page, None, "");
    tickets.rename(&mut w, "Cannot pay");
    let mut keys = Keys::new((page, block));
    let first = keys.press(&mut w, "Por");
    w.finish_typing().unwrap();
    let Work::Decide(task, ask) = w.next_work(true).unwrap() else {
        panic!("a row to decide")
    };
    let second = keys.press(&mut w, "to");
    w.finish_typing().unwrap();
    let decided = w.decided(&task, &ask, &high()).unwrap();
    let Decided::Ran(ran) = decided else {
        panic!("a run, not {decided:?}")
    };
    let run = ran.outcome.unwrap().unwrap();
    let third = keys.press(&mut w, "!");
    w.finish_typing().unwrap();
    keys.check(&mut w);
    let newest = w.history(None, 4).unwrap().into_iter().map(|one| one.id);
    let order = [&third, &run, &second, &first].map(ActionId::clone);
    assert_eq!(newest.collect::<Vec<_>>(), order);
    w.undo(&owner()).unwrap().unwrap();
    let typed = |w: &mut Workspace<Flaky>, keys: &Keys| text_of(w, &keys.place.0, &keys.place.1);
    assert_eq!(typed(&mut w, &keys).unwrap(), "", "one step is one word");
    assert!(tickets.filled(&mut w), "Undo leaves the run alone");
    w.redo(&owner()).unwrap().unwrap();
    keys.check(&mut w);
    w.revert(&owner(), &[run]).unwrap();
    keys.check(&mut w);
    assert!(!tickets.filled(&mut w));
    w.undo(&owner()).unwrap().unwrap();
    assert!(tickets.filled(&mut w), "Undo brings the filled value back");
    keys.check(&mut w);
}

#[test]
fn a_waiting_draft_refuses_only_the_run_that_writes_on_its_page() {
    let (mut w, _, home) = started::<Flaky>();
    let shown = Tickets::new(&mut w, &home, "Tickets");
    let other = Tickets::new(&mut w, &home, "Requests");
    let page = w.row_page(&other.table, &other.row).unwrap();
    let (block, _) = add_text(&mut w, &page, None, "");
    let value = SectionEdit::Value {
        at: 1,
        formula: format!("SUM({{{}.{}}})", shown.table, shown.points),
    };
    let edit = Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![value],
    };
    apply(&mut w, edit).unwrap();
    shown.rename(&mut w, "Cannot pay");
    other.rename(&mut w, "Cannot open");
    let mut keys = Keys::new((page, block));
    keys.press(&mut w, "Porto");
    w.store.writes_left = Some(0);
    w.finish_typing().unwrap_err();
    w.store.writes_left = None;
    assert_eq!(work(&mut w), Some(Decided::Nothing));
    assert!(matches!(work(&mut w), Some(Decided::Ran(_))));
}
