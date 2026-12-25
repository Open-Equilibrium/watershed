use super::brought_templates::{as_template, page};
use super::*;
use liquid_core::{AutomationSetup, Changed, Document, Heard, MemoryStore, Step, Store, Write};
use std::collections::BTreeSet;

pub(super) struct Customers {
    pub(super) w: Workspace,
    pub(super) area: AreaId,
    pub(super) table: BlockId,
    pub(super) row: RowId,
    pub(super) template: PageId,
    pub(super) agenda: BlockId,
}

pub(super) fn sets(table: &BlockId, template: Option<&PageId>) -> Mutation {
    SetPageTemplate {
        block: table.clone(),
        template: template.cloned(),
    }
}

pub(super) fn told_on(w: &mut Workspace, page: &PageId, changed: &[Changed]) -> Vec<Changed> {
    let blocks = w.views(page, 0, usize::MAX).unwrap().into_iter();
    let heard = blocks.map(|view| view.block).collect();
    let heard = Heard::from([(page.clone(), heard)]);
    w.changed_on_shown(&heard, changed)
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
        apply(&mut w, DeletePage { page: draft }).unwrap();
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

    pub(super) fn on_devices<const N: usize>(&mut self) -> [Self; N] {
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

    fn documents(&mut self) -> [Document; 4] {
        [
            Document::Workspace,
            Document::Page(self.template.clone()),
            Document::Table(self.table.clone()),
            Document::Page(self.page()),
        ]
    }

    pub(super) fn receive(&mut self, others: &mut [&mut Self]) {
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

    pub(super) fn shown(&mut self) -> (Vec<(ViewId, BlockId)>, Vec<String>) {
        let page = self.page();
        let views = self.w.views(&page, 0, usize::MAX).unwrap().into_iter();
        let ids = views.map(|view| (view.id, view.block)).collect();
        (ids, self.texts())
    }
}

pub(super) fn all_agree(
    one: &mut Customers,
    other: &mut Customers,
    third: &mut Customers,
) -> Vec<String> {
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
fn a_page_once_written_on_stays_with_its_row_after_undo() {
    let mut c = Customers::new();
    let first = c.write("Called on Monday");
    c.change_template("Who writes to them");
    c.w.revert(&owner(), &[first.action]).unwrap();
    let kept = ["# Contact", "Who calls them"];
    assert_eq!(c.texts(), kept);
    assert!(c.written());
    c.open_again();
    assert_eq!(c.texts(), kept);
    let (table, page) = (c.table.clone(), c.template.clone());
    apply(&mut c.w, sets(&table, None)).unwrap();
    assert_eq!(c.texts(), kept);
    apply(&mut c.w, DeletePage { page }).unwrap();
    assert_eq!(c.texts(), kept);
    c.open_again();
    assert_eq!(c.texts(), kept);
    assert!(c.written());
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
        outside: false,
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

#[test]
fn a_template_that_grows_beyond_the_limit_is_still_shown_and_says_so() {
    let mut c = Customers::new();
    let grows = |c: &mut Customers, blocks: usize| {
        let template = c.template.clone();
        while c.w.views(&template, 0, usize::MAX).unwrap().len() < blocks {
            section(&mut c.w, &template, None, "More");
        }
    };
    grows(&mut c, 200);
    assert!(!c.w.outgrown(&c.template).unwrap());
    grows(&mut c, 201);
    assert!(c.w.outgrown(&c.template).unwrap());
    assert_eq!(c.texts().len(), 201);
    c.write("Called on Monday");
    assert_eq!(c.texts().len(), 202);

    let (table, template) = (c.table.clone(), c.template.clone());
    apply(&mut c.w, sets(&table, None)).unwrap();
    let refused = apply(&mut c.w, sets(&table, Some(&template))).unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
}

#[test]
fn packing_a_page_that_only_shows_its_template_stores_nothing_of_it() {
    let mut c = Customers::new();
    let (table, template) = (c.table.clone(), c.template.clone());
    apply(&mut c.w, sets(&table, None)).unwrap();
    let page = c.page();
    let (block, view) = section(&mut c.w, &page, None, "");
    let seed = std::iter::successors(Some(7_u64), |at| {
        Some(at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1))
    });
    let long = seed.map(|at| char::from(33 + (at >> 33) as u8 % 90));
    let title = RenameView {
        page: page.clone(),
        view: view.clone(),
        title: long.take(1_400_000).collect(),
    };
    apply(&mut c.w, title).unwrap();
    for _ in 0..=liquid_core::BIG_LOOSE_CHUNKS {
        apply(&mut c.w, splice(&page, &block, 1, 0, "a")).unwrap();
    }
    apply(
        &mut c.w,
        RemoveView {
            page: page.clone(),
            view,
        },
    )
    .unwrap();
    let document = Document::Page(page.clone());
    c.w.close_page(&page);
    apply(&mut c.w, sets(&table, Some(&template))).unwrap();

    let shown = c.texts();
    assert!(!shown.is_empty(), "it shows the template");
    let chunks = |w: &mut Workspace| {
        let mut store = w.replace_store(MemoryStore::default());
        let chunks = store.chunks(&document).unwrap();
        w.replace_store(store);
        chunks
    };
    assert_eq!(c.texts(), shown);
    assert!(c.w.loose_documents().unwrap().contains(&document));
    let packed = c.w.loose_document(&document).unwrap().packed().unwrap();
    assert!(c.w.replace_packed(packed).unwrap());
    assert_eq!(chunks(&mut c.w).len(), 1);
    c.open_again();
    assert_eq!(c.texts(), shown);
    c.change_template("Agenda, changed");
    assert_ne!(c.texts(), shown, "it still follows the template");
    c.write("Call them");
    assert_eq!(c.texts().last().map(String::as_str), Some("Call them"));
}

#[test]
fn a_page_that_only_shows_its_template_is_never_loose() {
    let mut c = Customers::new();
    let document = Document::Page(c.page());
    c.texts();
    for _ in 0..2 {
        assert!(!c.w.loose_documents().unwrap().contains(&document));
        assert_eq!(c.w.loose_document(&document).err(), Some(Error::NotFound));
        c.w.set_resting_bytes(0);
        c.w.rest_unkept(|_| false);
    }
    assert!(!c.stored());
}
