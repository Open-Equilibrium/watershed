use crate::common;

use std::path::PathBuf;

use common::*;
use liquid_core::{
    Answer, AreaId, Asking, AutomationSetup, BlockId, Cell, Changed, ChartSource, ChartValue,
    Created, Document, FieldKind, Fill, LineSetup, LineStyle, MemoryStore,
    Mutation::{self, *},
    PageId, Purge, SectionEdit, Shown, SourceId, Step, Trigger, Unsure,
};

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
    let of_page = serde_json::json!({"page": ledger.page.to_string()});
    let read = w.cli(owner(), "page read", of_page).unwrap().0;
    assert!(read["problem"].is_string(), "{read}");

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
fn a_value_of_a_file_and_a_removed_line_comes_back_with_the_file_of_today() {
    let (mut w, ledger) = Ledger::new("file-gone-line");
    let (lines, line) = calculation(&mut w, &ledger.page);
    let five = SetLine {
        page: ledger.page.clone(),
        block: lines.clone(),
        line: line.clone(),
        setup: LineSetup {
            label: "Fixed".into(),
            formula: "5".into(),
            style: LineStyle::Plain,
        },
    };
    apply(&mut w, five).unwrap();
    let total = section(&mut w, &ledger.page, None, "").0;
    let formula = format!("{}+{{{}.{lines}.{line}}}", ledger.sum, ledger.page);
    let edits = vec![SectionEdit::Value { at: 1, formula }];
    let value = EditSection {
        page: ledger.page.clone(),
        block: total.clone(),
        edits,
    };
    apply(&mut w, value).unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "905");

    let views = w.views(&ledger.page, 0, usize::MAX).unwrap();
    let view = views.into_iter().find(|view| view.block == lines).unwrap();
    let remove = RemoveView {
        page: ledger.page.clone(),
        view: view.id,
    };
    apply(&mut w, remove).unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "#REF!");
    ledger.write("950");
    w.source_changed(&ledger.source).unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "#REF!");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(ledger.shows(&mut w, &total), "955");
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

#[test]
fn a_filling_run_tells_that_the_values_it_reaches_changed() {
    let (mut w, _, page) = private_page("Triage");
    let (tickets, _) = table(&mut w, &page, "Tickets");
    let name = w.database(&tickets).unwrap().unwrap().fields[0].id.clone();
    let level = field(&mut w, &tickets, "Priority", FieldKind::Select);
    option(&mut w, &tickets, &level, "High");
    option(&mut w, &tickets, &level, "Low");
    let fill = Fill {
        read: vec![name.clone()],
        fill: vec![level.clone()],
        instruction: "High when customers are waiting".into(),
        like: 10,
        unsure: Unsure::default(),
    };
    let setup = Box::new(AutomationSetup {
        name: "Triage".into(),
        trigger: Some(Trigger::RowAdded(tickets.clone())),
        conditions: Vec::new(),
        steps: vec![Step::Fill(Box::new(fill)).into()],
        outside: false,
    });
    let Created::Automation(automation) = created(&mut w, CreateAutomation { setup }) else {
        panic!("an Automation")
    };
    let on = true;
    let _ = apply(&mut w, SetAutomationOn { automation, on });
    let block = section(&mut w, &page, None, "").0;
    let formula = format!("COUNTIF({{{tickets}.{level}}}, \"High\")");
    let add = EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Value { at: 1, formula }],
    };
    apply(&mut w, add).unwrap();
    let first = row(&mut w, &tickets);
    set_cell(&mut w, &tickets, &first, &name, Cell::Text("Down".into()));

    let waiting = w.asks().unwrap().into_iter();
    let ids: Vec<_> = waiting.map(|waiting| waiting.id).collect();
    w.confirm_asks(&ids, &[]).unwrap();
    let Asking::Ask(question, _) = w.ask(&ids[0]).unwrap() else {
        panic!("a question")
    };
    let answers = [Answer {
        percents: vec![88, 12],
        unsure: None,
    }];
    let ran = w.answer(&ids[0], question, &answers).unwrap().unwrap();
    let changed = Changed::Block(page, block);
    assert!(ran.changed.contains(&changed), "{:?}", ran.changed);
}
