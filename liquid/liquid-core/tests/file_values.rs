#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use common::*;
use liquid_core::{
    Actor, Answer, AreaId, Ask, Asking, AutomationSetup, BlockId, BlockKind, Cell, Changed,
    ChartSource, ChartValue, Choice, Created, Document, Error, FieldKind, Fill, LineSetup,
    LineStyle, MarkState, MemoryStore,
    Mutation::{self, *},
    PageId, Purge, SectionEdit, Shown, SourceId, Step, Template, Trigger, Unsure,
};
use serde_json::json;

const NOT_COMPUTED: &str = "Not computed yet: Liquid cannot read a Source it uses.";

struct Ledger {
    folder: Folder,
    path: PathBuf,
    area: AreaId,
    page: PageId,
    source: SourceId,
    sum: String,
}

impl Ledger {
    fn new(name: &str) -> (Workspace, Self) {
        let (mut w, area, page) = private_page("Budget");
        let folder = Folder::new(name);
        let path = folder.0.join("ledger.csv");
        spend(&path, "900");
        let added = w.add_source(&owner(), &area, None, path.to_str().unwrap());
        let Some(Created::Source(source)) = added.unwrap().created else {
            panic!("a Source")
        };
        let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
            panic!("a table")
        };
        let sum = format!("SUM({{{source}.{}}})", csv.columns[1].id);
        let ledger = Self {
            folder,
            path,
            area,
            page,
            source,
            sum,
        };
        (w, ledger)
    }

    fn write(&self, sum: &str) {
        spend(&self.path, sum);
    }

    fn lose(&self) {
        std::fs::remove_file(&self.path).unwrap();
    }

    fn value(&self, w: &mut Workspace) -> BlockId {
        let block = section(w, &self.page, None, "").0;
        apply(w, self.add_value(&block, 1)).unwrap();
        block
    }

    fn add_value(&self, block: &BlockId, at: usize) -> Mutation {
        EditSection {
            page: self.page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Value {
                at,
                formula: self.sum.clone(),
            }],
        }
    }

    fn type_after(&self, block: &BlockId, text: &str) -> Mutation {
        EditSection {
            page: self.page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Insert {
                at: 2,
                text: text.into(),
                marks: Vec::new(),
            }],
        }
    }

    fn shows(&self, w: &mut Workspace, block: &BlockId) -> String {
        paragraphs(w, &self.page, block).unwrap().concat()
    }

    fn share(&self, w: &mut Workspace, other: &mut Workspace) {
        let documents = [
            Document::Workspace,
            Document::Area(self.area.clone()),
            Document::Source(self.source.clone()),
            Document::Page(self.page.clone()),
        ];
        for document in documents {
            receive(w, other, &document);
        }
    }
}

fn spend(path: &std::path::Path, sum: &str) {
    std::fs::write(path, format!("Date,Amount\n2026-10-24,{sum}\n")).unwrap();
}

fn steps(w: &mut Workspace) -> usize {
    w.history(None, 100).unwrap().len()
}

#[test]
fn a_value_is_computed_as_soon_as_its_file_is_back() {
    let (mut w, ledger) = Ledger::new("file-back");
    let of_file = ChartSource::Source(ledger.source.clone());
    let of_file = chart(&mut w, &ledger.page, of_file, ChartValue::Count);
    let old = ledger.value(&mut w);
    ledger.lose();
    let new = ledger.value(&mut w);
    let chart_read = |w: &mut Workspace| w.chart(&ledger.page, &of_file).unwrap().unwrap();
    assert_eq!(
        [&old, &new].map(|block| ledger.shows(&mut w, block)),
        ["900", "–"]
    );
    let lost = chart_read(&mut w);
    assert_eq!(lost.source_name.as_deref(), Some("ledger.csv"));
    let problem = lost.problem.unwrap();
    assert_eq!(problem.deleted(), None);
    for may_change in [false, true] {
        assert_eq!(
            problem.says(may_change),
            "Liquid cannot read the file of this Source."
        );
    }
    let before = steps(&mut w);
    assert_eq!(w.source_changed(&ledger.source).unwrap(), []);
    assert_eq!(w.values_shown(&ledger.page, &new).unwrap(), []);

    ledger.write("950");
    let changed = w.source_changed(&ledger.source).unwrap();
    assert_eq!(changed.len(), 2);
    assert_eq!(
        [&old, &new].map(|block| ledger.shows(&mut w, block)),
        ["950", "950"]
    );
    assert_eq!(chart_read(&mut w).points.len(), 1);
    assert_eq!(steps(&mut w), before);
    assert_eq!(w.source_changed(&ledger.source).unwrap(), []);
    let mut again = Workspace::open(w.into_store()).unwrap();
    assert_eq!(ledger.shows(&mut again, &new), "950");
    let found = again.search("950", liquid_core::Found::Text, 10).unwrap();
    assert_eq!(found.len(), 2);
}

#[test]
fn a_page_shown_after_its_file_changed_computes_its_values() {
    let (mut w, ledger) = Ledger::new("file-shown");
    let first = ledger.value(&mut w);
    let second = ledger.value(&mut w);
    ledger.lose();
    let empty = ledger.value(&mut w);
    ledger.write("900");
    assert_eq!(w.values_shown(&ledger.page, &first).unwrap(), []);
    assert_eq!(w.values_shown(&ledger.page, &empty).unwrap().len(), 1);
    assert_eq!(ledger.shows(&mut w, &empty), "900");
    ledger.write("950");
    assert_eq!(w.values_shown(&ledger.page, &first).unwrap().len(), 3);
    for block in [&first, &second, &empty] {
        assert_eq!(ledger.shows(&mut w, block), "950");
    }
}

#[test]
fn an_undo_after_a_file_changed_takes_back_the_last_step_of_the_person() {
    let (mut w, ledger) = Ledger::new("file-undo");
    let block = section(&mut w, &ledger.page, None, "").0;
    let add = ledger.add_value(&block, 1);
    let paid = ledger.type_after(&block, " paid");
    let remove = splice(&ledger.page, &block, 1, 1, "");
    let turn = |sum: &str, w: &mut Workspace| {
        ledger.write(sum);
        w.source_changed(&ledger.source).unwrap();
        ledger.shows(w, &block)
    };
    apply(&mut w, add).unwrap();
    assert_eq!(turn("910", &mut w), "910");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "");
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "910");

    apply(&mut w, paid).unwrap();
    assert_eq!(turn("920", &mut w), "920 paid");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "920");

    apply(&mut w, remove).unwrap();
    assert_eq!(turn("930", &mut w), "");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "930");
}

#[test]
fn a_file_that_changed_is_nobodys_work_to_review() {
    let (mut w, ledger) = Ledger::new("file-review");
    let scribe = scribe(&mut w, Template::CanEdit);
    let block = section(&mut w, &ledger.page, None, "").0;
    let written = apply_as(&mut w, &scribe, ledger.add_value(&block, 1));
    let paid = apply_as(&mut w, &scribe, ledger.type_after(&block, " paid"));
    let marks = |w: &mut Workspace| {
        let waiting = w.to_review().unwrap().len();
        let later = w.later_change(std::slice::from_ref(&paid)).unwrap();
        (waiting, later, steps(w))
    };
    let before = marks(&mut w);
    ledger.write("950");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "950 paid");
    assert_eq!(marks(&mut w), before);
    w.revert(&owner(), &[paid]).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "950");
    w.revert(&owner(), &[written]).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "");
}

fn apply_as(w: &mut Workspace, actor: &Actor, mutation: Mutation) -> liquid_core::ActionId {
    let request = liquid_core::Request {
        actor: actor.clone(),
        origin: liquid_core::Origin::Cli,
        mutation,
    };
    w.apply(request).unwrap().action
}

#[test]
fn two_devices_with_two_files_do_not_write_over_each_other() {
    let (w, ledger) = Ledger::new("file-devices");
    let store = w.into_store();
    let open = |store: MemoryStore| Workspace::open(store).unwrap();
    let (mut desk, mut laptop) = (open(store.clone()), open(store));
    let elsewhere = ledger.folder.0.join("elsewhere.csv");
    spend(&elsewhere, "50");
    let path = elsewhere.to_str().unwrap();
    laptop
        .locate_source(&owner(), &ledger.source, path)
        .unwrap();

    let block = ledger.value(&mut desk);
    ledger.share(&mut laptop, &mut desk);
    let look = |w: &mut Workspace| {
        w.values_shown(&ledger.page, &block).unwrap();
        w.source_changed(&ledger.source).unwrap();
        ledger.shows(w, &block)
    };
    for _ in 0..2 {
        assert_eq!(look(&mut laptop), "900");
        page(&mut laptop, &ledger.area, "Another");
        assert_eq!(ledger.shows(&mut laptop, &block), "900");
        ledger.share(&mut desk, &mut laptop);
        assert_eq!(look(&mut desk), "900");
    }
    let typed = ledger.type_after(&block, " paid");
    apply(&mut laptop, typed).unwrap();
    assert_eq!(ledger.shows(&mut laptop, &block), "900 paid");
    apply(&mut laptop, splice(&ledger.page, &block, 2, 5, "")).unwrap();
    assert_eq!(ledger.shows(&mut laptop, &block), "900");
    ledger.share(&mut desk, &mut laptop);

    spend(&elsewhere, "60");
    assert_eq!(look(&mut laptop), "60");
    ledger.share(&mut desk, &mut laptop);
    assert_eq!(look(&mut desk), "60");
    page(&mut desk, &ledger.area, "Later");
    assert_eq!(ledger.shows(&mut desk, &block), "60");

    ledger.write("950");
    assert_eq!(look(&mut desk), "950");
    ledger.share(&mut laptop, &mut desk);
    assert_eq!(look(&mut laptop), "950");
}

#[test]
fn a_value_over_a_file_and_a_table_follows_the_table_after_it_came_back() {
    let (mut w, ledger) = Ledger::new("file-table");
    let (table, _) = table(&mut w, &ledger.page, "Trips");
    let price = field(&mut w, &table, "Price", FieldKind::Number);
    let row = row(&mut w, &table);
    let block = section(&mut w, &ledger.page, None, "").0;
    let costs = |w: &mut Workspace, price_now: f64| {
        set_cell(w, &table, &row, &price, Cell::Number(price_now));
        ledger.shows(w, &block)
    };
    costs(&mut w, 10.0);
    let edits = vec![SectionEdit::Value {
        at: 1,
        formula: format!("{}+SUM({{{table}.{price}}})", ledger.sum),
    }];
    let (page, value) = (ledger.page.clone(), block.clone());
    let add = EditSection {
        page,
        block: value,
        edits,
    };
    apply(&mut w, add).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "910");
    let delete = DeleteTable {
        block: table.clone(),
    };
    apply(&mut w, delete).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "#REF!");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "910");
    assert_eq!(costs(&mut w, 20.0), "920");
}

#[test]
fn a_result_an_undo_brings_back_is_checked_against_what_is_there_now() {
    let (mut w, ledger) = Ledger::new("file-brought-back");
    let elsewhere = common::area(&mut w, "Elsewhere");
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let trips = table_in_area(&mut w, &elsewhere, "Trips");
    let price = field(&mut w, &trips, "Price", FieldKind::Number);
    let row = row(&mut w, &trips);
    set_cell(&mut w, &trips, &row, &price, Cell::Number(10.0));
    let block = section(&mut w, &ledger.page, None, "").0;
    let add = EditSection {
        page: ledger.page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Value {
            at: 1,
            formula: format!("{}+SUM({{{trips}.{price}}})", ledger.sum),
        }],
    };
    apply(&mut w, add).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "910");
    let delete = DeleteTable { block: trips };
    let deleted = apply(&mut w, delete).unwrap().action;
    let away = w.revert(&owner(), &[made]).unwrap().action;
    assert_eq!(ledger.shows(&mut w, &block), "#REF!");
    w.revert(&owner(), &[deleted]).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "#REF!");
    w.revert(&owner(), &[away]).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "910");
}

#[test]
fn two_values_of_one_formula_in_a_text_show_one_result() {
    let (mut w, ledger) = Ledger::new("file-twice");
    let block = ledger.value(&mut w);
    ledger.write("950");
    apply(&mut w, ledger.add_value(&block, 2)).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "950950");
    ledger.lose();
    apply(&mut w, ledger.add_value(&block, 3)).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "950950–");
    ledger.write("950");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "950950950");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "950950");
}

#[test]
fn a_value_over_a_source_follows_what_happens_to_the_source() {
    let (mut w, ledger) = Ledger::new("file-removed");
    let block = ledger.value(&mut w);
    let remove = RemoveSource {
        source: ledger.source.clone(),
    };
    apply(&mut w, remove).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "#REF!");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "900");
}

#[test]
fn liq_says_why_a_page_holds_no_result_yet() {
    let (mut w, ledger) = Ledger::new("file-liq");
    let read = |w: &mut Workspace| {
        let page = json!({"page": ledger.page.to_string()});
        w.cli(owner(), "page read", page).unwrap().0
    };
    ledger.value(&mut w);
    assert_eq!(read(&mut w).get("problem"), None);
    ledger.lose();
    ledger.value(&mut w);
    let answer = read(&mut w);
    assert_eq!(answer["problem"], NOT_COMPUTED);
    let markdown = answer["markdown"].as_str().unwrap();
    let values: Vec<&str> = markdown.split("](liquid://value/").collect();
    assert_eq!(values.len(), 3);
    assert!(
        values[0].ends_with("[–") && values[1].ends_with("[900"),
        "{markdown}"
    );
    ledger.write("900");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(read(&mut w).get("problem"), None);
}

#[test]
fn only_a_recorded_purge_says_that_data_was_deleted_for_good() {
    let (mut w, ledger) = Ledger::new("file-purge");
    let of_file = ChartSource::Source(ledger.source.clone());
    let of_file = chart(&mut w, &ledger.page, of_file, ChartValue::Count);
    let problem = |w: &mut Workspace| {
        let chart = w.chart(&ledger.page, &of_file).unwrap().unwrap();
        let problem = chart.problem.unwrap();
        assert_eq!(problem.deleted(), Some("Deleted Source"));
        problem.says(false)
    };
    let remove = RemoveSource {
        source: ledger.source.clone(),
    };
    apply(&mut w, remove).unwrap();
    let deleted = "The Source this Chart shows was deleted.";
    assert_eq!(problem(&mut w), deleted);
    let store = w.into_store();
    let document = Document::Source(ledger.source.clone());
    let write = liquid_core::Write::Remove {
        document: document.clone(),
    };
    let mut not_here = store.clone();
    liquid_core::Store::migrate(&mut not_here, &[write]).unwrap();
    let mut not_here = Workspace::open(not_here).unwrap();
    assert_eq!(problem(&mut not_here), deleted);
    let (mut unread, _) = unread_document(Workspace::open(store.clone()).unwrap(), &document);
    assert_eq!(problem(&mut unread), deleted);

    let mut w = Workspace::open(store).unwrap();
    let purge = Purge::Source(ledger.source.clone());
    w.purge(&owner(), &purge).unwrap();
    assert_eq!(
        problem(&mut w),
        "The Source this Chart shows was deleted for good."
    );
}

fn automation(w: &mut Workspace, table: &BlockId, step: Step) {
    let setup = Box::new(AutomationSetup {
        name: "Triage".into(),
        trigger: Some(Trigger::RowAdded(table.clone())),
        conditions: Vec::new(),
        steps: vec![step.into()],
        outside: false,
    });
    let Created::Automation(automation) = created(w, CreateAutomation { setup }) else {
        panic!("an Automation")
    };
    let on = true;
    let switched = apply(w, SetAutomationOn { automation, on });
    assert!(matches!(switched, Ok(_) | Err(Error::NoChange)));
}

fn asked(w: &mut Workspace) -> (String, u64, Ask) {
    let asks = w.asks().unwrap().into_iter();
    let ids: Vec<_> = asks.map(|waiting| waiting.id).collect();
    w.confirm_asks(&ids, &[]).unwrap();
    match w.ask(&ids[0]).unwrap() {
        Asking::Ask(question, ask) => (ids[0].clone(), question, ask),
        other => panic!("a question, not {other:?}"),
    }
}

#[test]
fn what_ai_fills_in_reaches_a_value_and_stays_what_ai_filled_in() {
    let (mut w, ledger) = Ledger::new("file-filled");
    let (tickets, _) = table(&mut w, &ledger.page, "Tickets");
    let name = w.database(&tickets).unwrap().unwrap().fields[0].id.clone();
    let level = field(&mut w, &tickets, "Priority", FieldKind::Select);
    let high = option(&mut w, &tickets, &level, "High");
    option(&mut w, &tickets, &level, "Low");
    let fill = Fill {
        read: vec![name.clone()],
        fill: vec![level.clone()],
        instruction: "High when customers are waiting".into(),
        like: 10,
        unsure: Unsure::default(),
    };
    automation(&mut w, &tickets, Step::Fill(Box::new(fill)));
    let formula = format!("{}+COUNTIF({{{tickets}.{level}}}, \"High\")", ledger.sum);
    let block = section(&mut w, &ledger.page, None, "").0;
    let edits = vec![SectionEdit::Value { at: 1, formula }];
    let add = EditSection {
        page: ledger.page.clone(),
        block: block.clone(),
        edits,
    };
    apply(&mut w, add).unwrap();

    let first = row(&mut w, &tickets);
    set_cell(&mut w, &tickets, &first, &name, Cell::Text("Down".into()));
    assert_eq!(ledger.shows(&mut w, &block), "900");
    let answers = [Answer {
        percents: vec![88, 12],
        unsure: None,
    }];
    let (id, question, _) = asked(&mut w);
    let ran = w.answer(&id, question, &answers).unwrap().unwrap();
    let changed = Changed::Block(ledger.page.clone(), block.clone());
    assert!(ran.changed.contains(&changed), "{:?}", ran.changed);
    assert_eq!(ledger.shows(&mut w, &block), "901");
    let run = w.history(None, 1).unwrap().remove(0);
    assert!(matches!(run.actor, Actor::Automation(_)), "{run:?}");

    let filled = |w: &mut Workspace| {
        let rows = w.rows(&tickets, &all()).unwrap().rows;
        let one = rows.into_iter().find(|one| one.id == first).unwrap();
        let mark = one.marks.first().map(|(_, mark)| mark.state.clone());
        (one.cell(&level).cloned(), mark)
    };
    let by_ai = MarkState::Filled(Choice::Option(high.clone()));
    let as_filled = (Some(Cell::Select(high.clone())), Some(by_ai));
    assert_eq!(filled(&mut w), as_filled);
    ledger.write("950");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "951");
    assert_eq!(filled(&mut w), as_filled);
    assert_eq!(w.history(None, 1).unwrap()[0].id, run.id);
    let second = row(&mut w, &tickets);
    set_cell(&mut w, &tickets, &second, &name, Cell::Text("Slow".into()));
    assert_eq!(asked(&mut w).2.examples, []);

    ledger.lose();
    w.revert(&owner(), std::slice::from_ref(&run.id)).unwrap();
    assert_eq!(filled(&mut w).0, None);
    assert_eq!(ledger.shows(&mut w, &block), "951");
    ledger.write("970");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(ledger.shows(&mut w, &block), "970");
}

#[test]
fn what_an_automation_made_comes_back_with_the_results_of_today() {
    let (mut w, ledger) = Ledger::new("file-made");
    let template = common::page(&mut w, &ledger.area, "Month");
    let (lines, line) = calculation(&mut w, &template);
    let five = SetLine {
        page: template.clone(),
        block: lines,
        line,
        setup: LineSetup {
            label: "Fixed".into(),
            formula: "5".into(),
            style: LineStyle::Plain,
        },
    };
    apply(&mut w, five).unwrap();
    let text = section(&mut w, &template, None, "").0;
    let value = |page: &PageId, block: &BlockId, formula: String| EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Value { at: 1, formula }],
    };
    apply(&mut w, value(&template, &text, ledger.sum.clone())).unwrap();
    let (tickets, _) = table(&mut w, &ledger.page, "Tickets");
    let make = Step::CreatePage {
        template: template.clone(),
        area: ledger.area.clone(),
        parent: None,
        title: None,
        row: false,
    };
    automation(&mut w, &tickets, make);
    let known: Vec<_> = w.pages(&ledger.area).unwrap();
    row(&mut w, &tickets);
    let run = w.history(None, 1).unwrap().remove(0);
    assert!(matches!(run.actor, Actor::Automation(_)), "{run:?}");
    let mut pages = w.pages(&ledger.area).unwrap();
    pages.retain(|page| known.iter().all(|known| known.id != page.id));
    let made = pages.remove(0).id;
    let blocks = w.views(&made, 0, 100).unwrap();
    let of = |kind| {
        let mut views = blocks.iter();
        views.find(|view| view.kind == kind).unwrap().block.clone()
    };
    let (lines, text) = (of(BlockKind::Calculation), of(BlockKind::Section));
    let line = w.calculation(&made, &lines).unwrap().unwrap().lines[0]
        .id
        .clone();
    let total = section(&mut w, &ledger.page, None, "").0;
    let formula = format!("{}+{{{made}.{lines}.{line}}}", ledger.sum);
    apply(&mut w, value(&ledger.page, &total, formula)).unwrap();
    let inside = |w: &mut Workspace| paragraphs(w, &made, &text).unwrap().concat();
    assert_eq!(inside(&mut w), "900");
    assert_eq!(ledger.shows(&mut w, &total), "905");

    w.revert(&owner(), std::slice::from_ref(&run.id)).unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "#REF!");
    ledger.write("950");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "#REF!");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "955");
    assert_eq!(inside(&mut w), "950");
}
