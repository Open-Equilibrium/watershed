use super::brought_templates::page;
use super::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Document, Grant, MemoryStore, Permission, Store, Target, Write,
};
use serde_json::json;

pub(super) struct Customers {
    pub(super) w: Workspace,
    pub(super) area: AreaId,
    pub(super) table: BlockId,
    row: RowId,
    pub(super) template: PageId,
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
        let template = as_template(&mut w, &draft);
        apply(&mut w, DeletePage { page: draft }).unwrap();
        apply(&mut w, sets(&table, Some(&template))).unwrap();
        Self {
            w,
            area,
            table,
            row,
            template,
        }
    }

    fn page(&mut self) -> PageId {
        self.w.row_page(&self.table, &self.row).unwrap()
    }

    fn texts(&mut self) -> Vec<String> {
        let page = self.page();
        let mut texts = texts(&mut self.w, &page).concat();
        texts.sort();
        texts
    }

    fn written(&mut self) -> bool {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        rows.into_iter().any(|row| row.page)
    }

    fn found(&mut self) -> usize {
        self.w
            .search("calls", liquid_core::Found::Text, 9)
            .unwrap()
            .len()
    }

    fn start(&mut self) -> Mutation {
        InsertTemplate {
            page: self.page(),
            after: None,
            template: self.template.clone(),
        }
    }

    fn starts(&mut self) -> Applied {
        let start = self.start();
        apply(&mut self.w, start).unwrap()
    }

    fn agent(&mut self, targets: Vec<(Target, Allows)>) -> Actor {
        let grants = targets.into_iter();
        let grants = grants.map(|(target, allows)| Grant { target, allows });
        let role = role(&mut self.w, grants.collect(), Vec::new());
        allow_role(&mut self.w, role);
        let profile = AgentProfileId::new("scribe");
        let agent = self.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
        agent.unwrap()
    }

    fn asks(&mut self, agent: &Actor, mutation: Mutation) -> Result<Applied, Error> {
        apply_as(&mut self.w, agent, mutation)
    }

    fn devices(self) -> [Self; 2] {
        let store = self.w.into_store();
        std::array::from_fn(|_| Self {
            w: Workspace::open(store.clone()).unwrap(),
            area: self.area.clone(),
            table: self.table.clone(),
            row: self.row.clone(),
            template: self.template.clone(),
        })
    }

    fn receives(&mut self, other: &mut Self) {
        let documents = [
            Document::Table(self.table.clone()),
            Document::Page(self.page()),
        ];
        let mut theirs = other.w.replace_store(MemoryStore::default());
        let mut store = self.w.replace_store(MemoryStore::default());
        for document in documents {
            let known = store.chunks(&document).unwrap();
            let new = theirs.chunks(&document).unwrap().into_iter();
            let new = new.filter(|chunk| !known.contains(chunk));
            let new = new.map(|chunk| Write::Append {
                document: document.clone(),
                chunk,
            });
            store.migrate(&new.collect::<Vec<_>>()).unwrap();
        }
        other.w.replace_store(theirs);
        self.w = Workspace::open(store).unwrap();
    }
}

const TEMPLATE: [&str; 2] = ["# Contact", "Who calls them"];

#[test]
fn a_page_nobody_has_written_on_is_empty_until_it_starts_in_one_step() {
    let mut c = Customers::new();
    let (page, found) = (c.page(), c.found());
    let read = json!({"page": page.as_str()});
    let (read, _) = c.w.cli(owner(), "page read", read).unwrap();
    assert_eq!(read["markdown"], json!("# \n"));
    assert!(c.texts().is_empty() && !c.written());
    let started = c.starts();
    assert_eq!(c.texts(), TEMPLATE);
    assert!(c.written());
    assert_eq!(c.found(), found + 1);
    c.w.revert(&owner(), &[started.action]).unwrap();
    assert!(c.texts().is_empty() && !c.written());
    assert_eq!(c.found(), found);
}

#[test]
fn undoing_a_start_keeps_words_typed_on_another_device() {
    let mut desk = Customers::new();
    desk.starts();
    let [mut desk, mut laptop] = desk.devices();
    let page = laptop.page();
    let block = laptop.w.views(&page, 0, 2).unwrap()[1].block.clone();
    apply(&mut laptop.w, splice(&page, &block, 1, 0, "Ada")).unwrap();
    desk.receives(&mut laptop);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.texts(), ["Ada"]);
    assert!(desk.written());
}

#[test]
fn devices_that_start_one_page_apart_keep_both_copies_and_every_word() {
    let twice = ["# Contact", "# Contact", "Ada calls them", "Who calls them"];
    let once = ["# Contact", "Ada calls them"];
    for before in [true, false] {
        let [mut desk, mut laptop] = Customers::new().devices();
        let started = desk.starts().action;
        laptop.starts();
        let page = laptop.page();
        let block = laptop.w.views(&page, 0, 2).unwrap()[1].block.clone();
        apply(&mut laptop.w, splice(&page, &block, 1, 3, "Ada")).unwrap();
        if before {
            desk.w
                .revert(&owner(), std::slice::from_ref(&started))
                .unwrap();
        }
        laptop.receives(&mut desk);
        desk.receives(&mut laptop);
        if !before {
            assert_eq!(
                (desk.texts(), laptop.texts()),
                (twice.map(Into::into).into(), twice.map(Into::into).into())
            );
            desk.w.revert(&owner(), &[started]).unwrap();
            laptop.receives(&mut desk);
        }
        assert_eq!(desk.texts(), once, "undone before they met: {before}");
        assert_eq!(laptop.texts(), once, "undone before they met: {before}");
    }
}

#[test]
fn taking_back_the_start_of_an_agent_tells_what_a_person_did_on_it() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let start = c.start();
    let started = c.asks(&agent, start).unwrap().action;
    let page = c.page();
    let rename = RenameView {
        view: c.w.views(&page, 0, 1).unwrap()[0].id.clone(),
        page,
        title: "Call first".into(),
    };
    apply(&mut c.w, rename).unwrap();
    let went = c.w.revert(&owner(), &[started]).unwrap().went;
    assert_eq!(went.len(), 1, "{went:?}");
}

#[test]
fn approval_needs_the_agent_to_still_read_the_page_template() {
    let mut c = Customers::new();
    apply(&mut c.w, sets(&c.table, None)).unwrap();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), SUGGEST)]);
    c.asks(&agent, sets(&c.table, Some(&c.template))).unwrap();
    let proposal = c.w.proposals().unwrap().remove(0).id;
    c.agent(vec![(Target::Table(c.table.clone()), SUGGEST)]);
    let approved = c.w.approve(&owner(), &Permission::Owner, &proposal);
    assert!(matches!(approved, Err(Error::Refused(_))));
    assert_eq!(c.w.proposals().unwrap()[0].id, proposal);
    let table = c.w.database(&c.table).unwrap().unwrap();
    assert!(table.page_template.is_none());
}

#[test]
fn a_role_names_only_a_template_it_reads_and_hears_only_of_its_deletion() {
    let mut c = Customers::new();
    let secret = area(&mut c.w, "Secret");
    let draft = page(&mut c.w, &secret, None, "Hidden plan");
    let template = as_template(&mut c.w, &draft);
    let table = c.table.clone();
    let here = (Target::Area(c.area.clone()), EDIT);
    let there = (Target::Area(secret), READ);
    let title = json!({"id": template.as_str(), "title": "Hidden plan"});
    let rows = [
        (
            vec![here.clone()],
            false,
            json!({"unavailable": true}),
            json!({"unavailable": true}),
        ),
        (vec![here, there], true, title, json!({"deleted": true})),
    ];
    for deleted in [false, true] {
        for (targets, reads, shown, gone) in &rows {
            let agent = c.agent(targets.clone());
            if !deleted {
                apply(&mut c.w, sets(&table, None)).unwrap();
                let named = c.asks(&agent, sets(&table, Some(&template)));
                assert_eq!(named.is_ok(), *reads, "{named:?}");
                if !reads {
                    apply(&mut c.w, sets(&table, Some(&template))).unwrap();
                }
            }
            let read = json!({"table": table.as_str()});
            let (read, _) = c.w.cli(agent, "table read", read).unwrap();
            assert_eq!(&read["page_template"], if deleted { gone } else { shown });
        }
        if !deleted {
            apply(
                &mut c.w,
                DeletePage {
                    page: template.clone(),
                },
            )
            .unwrap();
        }
    }
}
