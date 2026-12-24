use super::brought_templates::{as_template, page};
use super::*;
use liquid_core::{Action, AutomationSetup, Commit, Document, MemoryStore, Step, Store, Write};
use std::collections::BTreeSet;

pub(super) struct Customers {
    pub(super) w: Workspace,
    pub(super) area: AreaId,
    pub(super) table: BlockId,
    pub(super) row: RowId,
    pub(super) template: PageId,
    agenda: BlockId,
}

pub(super) fn sets(table: &BlockId, template: Option<&PageId>) -> Mutation {
    SetPageTemplate {
        block: table.clone(),
        template: template.cloned(),
    }
}

impl Customers {
    pub(super) fn new() -> Self {
        let (mut w, area, _) = private_page("Notes");
        let table = table_in_area(&mut w, &area, "Customers");
        let row = common::row(&mut w, &table);
        let draft = page(&mut w, &area, None, "Customer");
        let (_, first) = section(&mut w, &draft, None, "# Contact");
        section(&mut w, &draft, Some(&first), "Who calls them");
        let template = as_template(&mut w, &draft, Copied::default());
        let agenda = w.views(&template, 0, 10).unwrap()[1].block.clone();
        apply(&mut w, sets(&table, Some(&template))).unwrap();
        Self {
            w,
            area,
            table,
            row,
            template,
            agenda,
        }
    }

    pub(super) fn page(&mut self) -> PageId {
        self.w.row_page(&self.table, &self.row).unwrap()
    }

    pub(super) fn steps(&mut self) -> usize {
        self.w.history(None, 100).unwrap().len()
    }

    pub(super) fn texts(&mut self) -> Vec<String> {
        let page = self.page();
        texts(&mut self.w, &page).concat()
    }

    pub(super) fn written(&mut self) -> bool {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        rows.into_iter().any(|row| row.page)
    }

    pub(super) fn change_template(&mut self, text: &str) {
        let (template, block) = (self.template.clone(), self.agenda.clone());
        let held = paragraphs(&mut self.w, &template, &block).unwrap();
        let long = held.join("\n").encode_utf16().count();
        apply(&mut self.w, splice(&template, &block, 1, long, text)).unwrap();
    }

    pub(super) fn adds(&mut self, text: &str) -> Mutation {
        let page = self.page();
        let views = self.w.views(&page, 0, usize::MAX).unwrap();
        AddSection {
            id: None,
            page,
            after: views.last().map(|view| view.id.clone()),
            text: text.into(),
        }
    }

    pub(super) fn write(&mut self, text: &str) -> Applied {
        let add = self.adds(text);
        apply(&mut self.w, add).unwrap()
    }

    pub(super) fn stored(&mut self) -> bool {
        let page = Document::Page(self.page());
        let mut store = self.w.replace_store(MemoryStore::default());
        let stored = !store.chunks(&page).unwrap().is_empty();
        self.w.replace_store(store);
        stored
    }

    pub(super) fn open_again(&mut self) {
        let store = std::mem::replace(&mut self.w, workspace()).into_store();
        self.w = Workspace::open(store).unwrap();
    }

    fn on_devices<const N: usize>(&mut self) -> [Self; N] {
        let store = std::mem::replace(&mut self.w, workspace()).into_store();
        std::array::from_fn(|_| Self {
            w: Workspace::open(store.clone()).unwrap(),
            area: self.area.clone(),
            table: self.table.clone(),
            row: self.row.clone(),
            template: self.template.clone(),
            agenda: self.agenda.clone(),
        })
    }

    fn learn(&mut self, action: &Action) {
        let mut store = self.w.replace_store(MemoryStore::default());
        if store.action(&action.id).unwrap().is_none() {
            let commit = Commit {
                action,
                writes: Vec::new(),
                index: Vec::new(),
                redact: Vec::new(),
            };
            store.commit(&commit).unwrap();
        }
        self.w = Workspace::open(store).unwrap();
    }

    fn documents(&mut self) -> [Document; 4] {
        [
            Document::Workspace,
            Document::Page(self.template.clone()),
            Document::Table(self.table.clone()),
            Document::Page(self.page()),
        ]
    }

    fn receive(&mut self, others: &mut [&mut Self]) {
        for document in self.documents() {
            let mut store = self.w.replace_store(MemoryStore::default());
            let mut known = store.chunks(&document).unwrap();
            let mut new = Vec::new();
            for other in &mut *others {
                let mut theirs = other.w.replace_store(MemoryStore::default());
                for chunk in theirs.chunks(&document).unwrap() {
                    if !known.contains(&chunk) {
                        known.push(chunk.clone());
                        new.push(Write::Append {
                            document: document.clone(),
                            chunk,
                        });
                    }
                }
                other.w.replace_store(theirs);
            }
            store.migrate(&new).unwrap();
            self.w = Workspace::open(store).unwrap();
        }
    }

    fn shown(&mut self) -> (Vec<(ViewId, BlockId)>, Vec<String>) {
        let page = self.page();
        let views = self.w.views(&page, 0, usize::MAX).unwrap().into_iter();
        let ids = views.map(|view| (view.id, view.block)).collect();
        (ids, self.texts())
    }
}

fn all_agree(one: &mut Customers, other: &mut Customers, third: &mut Customers) -> Vec<String> {
    third.receive(&mut [one, other]);
    one.receive(&mut [other]);
    other.receive(&mut [one]);
    let shown = third.shown();
    assert_eq!(one.shown(), shown);
    assert_eq!(other.shown(), shown);
    let views: BTreeSet<_> = shown.0.iter().map(|(view, _)| view).collect();
    assert_eq!(views.len(), shown.0.len());
    shown.1
}

#[test]
fn devices_that_begin_a_page_offline_end_with_one_set_of_blocks() {
    let [mut desk, mut laptop, mut phone] = Customers::new().on_devices();
    let page = laptop.page();
    let block = laptop.w.views(&page, 0, 10).unwrap()[1].block.clone();
    desk.write("Called on Monday");
    apply(&mut laptop.w, splice(&page, &block, 1, 3, "Ada")).unwrap();
    let texts = all_agree(&mut desk, &mut laptop, &mut phone);
    assert_eq!(texts, ["# Contact", "Ada calls them", "Called on Monday"]);
}

#[test]
fn devices_that_begin_with_other_versions_of_the_template_lose_nothing() {
    for turned in [false, true] {
        let [mut desk, mut laptop, mut phone] = Customers::new().on_devices();
        laptop.change_template("Who writes to them");
        desk.write("Called on Monday");
        laptop.write("Wrote on Tuesday");
        let texts = match turned {
            true => all_agree(&mut laptop, &mut desk, &mut phone),
            false => all_agree(&mut desk, &mut laptop, &mut phone),
        };
        assert_eq!(phone.shown().0.len(), 4);
        let own = ["Called on Monday", "Wrote on Tuesday"];
        let mut all = [
            "# Contact",
            "Who calls them",
            "Who writes to them",
            own[0],
            own[1],
        ];
        let mut texts = texts;
        texts.sort();
        all.sort();
        assert_eq!(texts, all);
    }
}

#[test]
fn words_in_a_block_the_template_lost_come_back_from_history() {
    let [mut desk, mut laptop, mut phone] = Customers::new().on_devices();
    let first = desk.write("Called on Monday");
    desk.w.revert(&owner(), &[first.action]).unwrap();
    let template = desk.template.clone();
    let agenda = desk.w.views(&template, 0, 10).unwrap()[1].id.clone();
    let remove = RemoveView {
        page: template,
        view: agenda,
    };
    apply(&mut desk.w, remove).unwrap();
    desk.write("Called on Tuesday");
    let page = laptop.page();
    let block = laptop.w.views(&page, 0, 10).unwrap()[1].block.clone();
    let typed = apply(&mut laptop.w, splice(&page, &block, 1, 3, "Ada")).unwrap();
    let texts = all_agree(&mut desk, &mut laptop, &mut phone);
    assert_eq!(texts, ["# Contact", "Called on Tuesday"]);

    let mut history = laptop.w.history(None, 100).unwrap().into_iter();
    let action = history.find(|known| known.id == typed.action);
    let action = action.unwrap();
    for device in [&mut desk, &mut laptop, &mut phone] {
        device.learn(&action);
        let history = device.w.history(None, 100).unwrap();
        assert!(history.iter().any(|known| known.id == typed.action));
        device.w.restore(&owner(), &page, &typed.action).unwrap();
        assert!(device.texts().contains(&"Ada calls them".to_owned()));
        device.open_again();
        assert!(device.texts().contains(&"Ada calls them".to_owned()));
        assert!(device.written());
    }
}

#[test]
fn undo_of_the_first_write_lets_the_page_follow_its_template_again() {
    let mut c = Customers::new();
    let first = c.write("Called on Monday");
    c.change_template("Who writes to them");
    c.w.revert(&owner(), &[first.action]).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who writes to them"]);
    assert!(!c.written());
    c.open_again();
    assert_eq!(c.texts(), ["# Contact", "Who writes to them"]);
    c.change_template("Who visits them");
    assert_eq!(c.texts(), ["# Contact", "Who visits them"]);
    let again = c.write("Called on Tuesday");
    let all = ["# Contact", "Who visits them", "Called on Tuesday"];
    assert_eq!(c.texts(), all);
    c.open_again();
    assert_eq!(c.texts(), all);
    assert!(c.written());
    c.w.revert(&owner(), &[again.action]).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who visits them"]);
}

#[test]
fn undo_of_the_first_write_keeps_the_blocks_when_the_template_is_gone() {
    let mut c = Customers::new();
    let first = c.write("Called on Monday");
    let page = c.template.clone();
    let gone = apply(&mut c.w, DeletePage { page }).unwrap();
    let other = c.table.clone();
    let other = common::row(&mut c.w, &other);
    let row = std::mem::replace(&mut c.row, other);
    assert!(c.texts().is_empty());
    c.row = row;
    c.w.revert(&owner(), &[first.action]).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    assert!(!c.written());
    c.open_again();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    c.w.revert(&owner(), &[gone.action]).unwrap();
    c.change_template("Who writes to them");
    assert_eq!(c.texts(), ["# Contact", "Who writes to them"]);
}

#[test]
fn an_automation_puts_its_own_template_on_a_page_nobody_has_written_on() {
    let mut c = Customers::new();
    let area = c.area.clone();
    let draft = page(&mut c.w, &area, None, "Call");
    section(&mut c.w, &draft, None, "Agenda of the call");
    let call = as_template(&mut c.w, &draft, Copied::default());
    let step = Step::CreatePage {
        template: call,
        area,
        parent: None,
        title: None,
        row: true,
    };
    let setup = Box::new(AutomationSetup {
        name: "Begin the call".into(),
        trigger: Some(Trigger::RowAdded(c.table.clone())),
        conditions: Vec::new(),
        steps: vec![step.into()],
    });
    apply(&mut c.w, CreateAutomation { setup }).unwrap();
    c.row = common::row(&mut c.w, &c.table);
    assert_eq!(c.texts(), ["Agenda of the call"]);
    assert!(c.written());
    c.change_template("Who writes to them");
    c.open_again();
    assert_eq!(c.texts(), ["Agenda of the call"]);
}

#[test]
fn an_emptied_page_stays_empty() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let page = c.page();
    let views = c.w.views(&page, 0, usize::MAX).unwrap();
    let (first, last) = (views[0].id.clone(), views[2].id.clone());
    apply(&mut c.w, RemoveViews { page, first, last }).unwrap();
    assert!(c.texts().is_empty());
    c.open_again();
    assert!(c.texts().is_empty());
}

#[test]
fn a_page_whose_template_blocks_go_first_stays_empty() {
    let mut c = Customers::new();
    let page = c.page();
    let views = c.w.views(&page, 0, usize::MAX).unwrap();
    let (first, last) = (views[0].id.clone(), views[1].id.clone());
    apply(&mut c.w, RemoveViews { page, first, last }).unwrap();
    assert!(c.texts().is_empty());
    c.open_again();
    assert!(c.texts().is_empty());
}

#[test]
fn the_page_of_a_row_shows_the_template_of_its_table_and_stores_nothing() {
    let mut c = Customers::new();
    let before = c.steps();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    assert!(!c.stored() && !c.written());
    assert_eq!(c.steps(), before);
    let page = c.page();
    let place = c.w.row_place(&page).unwrap().unwrap();
    assert_eq!(place.shows, Some(c.template.clone()));
    let setting = c.w.database(&c.table).unwrap().unwrap().page_template;
    assert_eq!(setting, Some(c.template.clone()));

    apply(&mut c.w, sets(&c.table, None)).unwrap();
    assert!(c.texts().is_empty());
    assert_eq!(c.w.row_place(&page).unwrap().unwrap().shows, None);
}

#[test]
fn a_page_nobody_has_written_on_follows_its_template() {
    let mut c = Customers::new();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    c.change_template("Who writes to them");
    assert_eq!(c.texts(), ["# Contact", "Who writes to them"]);
    let template = c.template.clone();
    let first = c.w.views(&template, 0, 10).unwrap()[0].id.clone();
    let remove = RemoveView {
        page: template,
        view: first,
    };
    apply(&mut c.w, remove).unwrap();
    assert_eq!(c.texts(), ["Who writes to them"]);
}

#[test]
fn the_first_write_keeps_the_blocks_and_they_stay_from_then_on() {
    let mut c = Customers::new();
    let page = c.page();
    let shown = c.w.views(&page, 0, 10).unwrap();
    let before = c.steps();
    c.write("Called on Monday");
    let all = ["# Contact", "Who calls them", "Called on Monday"];
    assert_eq!(c.texts(), all);
    assert!(c.stored() && c.written());
    assert_eq!(c.steps(), before + 1);
    assert_eq!(c.w.row_place(&page).unwrap().unwrap().shows, None);

    c.change_template("Who writes to them");
    apply(&mut c.w, sets(&c.table, None)).unwrap();
    assert_eq!(c.texts(), all);
    c.open_again();
    assert_eq!(c.texts(), all);
    assert_eq!(c.w.views(&page, 0, 2).unwrap(), shown);
}

#[test]
fn an_edit_of_a_block_the_template_shows_is_a_first_write() {
    let mut c = Customers::new();
    let page = c.page();
    let block = c.w.views(&page, 0, 10).unwrap()[1].block.clone();
    assert_ne!(block, c.agenda);
    apply(&mut c.w, splice(&page, &block, 1, 3, "Ada")).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Ada calls them"]);
    c.open_again();
    assert_eq!(c.texts(), ["# Contact", "Ada calls them"]);
    let template = c.template.clone();
    assert_eq!(texts(&mut c.w, &template).concat()[1], "Who calls them");
}
