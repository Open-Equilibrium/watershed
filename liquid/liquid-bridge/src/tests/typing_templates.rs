use std::sync::mpsc::channel;

use liquid_core::{
    BlockId, BlockKind, Copied, CopiedPart, Created, Error, Layout, Mutation, PageId, Place, RowId,
    SectionEdit, Store, Workspace,
};

use super::typing::Failing;
use crate::replica_store::Fails;
use crate::state::locked;

struct Joining {
    failing: Failing,
    template: PageId,
    table: BlockId,
    row: RowId,
}

fn read<S: Store>(core: &mut Workspace<S>, page: &PageId) -> Vec<String> {
    let views = core.views(page, 0, 10).unwrap().into_iter();
    let texts = views.filter(|view| view.kind == BlockKind::Section);
    let texts: Vec<_> = texts.map(|view| view.block).collect();
    let mut found = Vec::new();
    for block in texts {
        let lines = core.section(page, &block).unwrap().unwrap();
        found.extend(lines.iter().map(liquid_core::Paragraph::text));
    }
    found
}

impl Joining {
    fn new(name: &str) -> Self {
        let failing = Failing::new(name);
        let page = PageId::parse(&failing.page).unwrap();
        let made = |mutation| {
            let applied = failing.workspace.mutate(mutation).unwrap();
            applied.created.unwrap()
        };
        let table = Mutation::AddDatabaseBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: "Tickets".into(),
            layout: Layout::Table,
        };
        let Created::Block { block: table, .. } = made(table) else {
            panic!("a Table")
        };
        let row = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Created::Row(row) = made(row) else {
            panic!("a row")
        };
        let save = Mutation::DuplicatePage {
            page,
            template: true,
            with: Copied::default(),
            id: None,
        };
        let Created::Page(template) = made(save) else {
            panic!("a template")
        };
        locked(&failing.workspace.inner).typing = Some(channel().0);
        Self {
            failing,
            template,
            table,
            row,
        }
    }

    fn joins(&self) -> Result<(), Error> {
        let part = CopiedPart {
            part: self.table.clone(),
            rows: true,
        };
        let join = Mutation::SetTemplateTables {
            page: self.template.clone(),
            with: Copied {
                tables: vec![part],
                ..Copied::default()
            },
        };
        let joined = self.failing.workspace.mutate(join);
        joined.map(drop)
    }

    fn types(&self, page: &PageId, text: &str) {
        let block = locked(&self.failing.workspace.inner)
            .workspace
            .views(page, 0, 10)
            .unwrap()
            .into_iter()
            .find(|view| view.kind == BlockKind::Section)
            .unwrap()
            .block;
        for (at, key) in (1..).zip(text.chars()) {
            let key = Mutation::EditSection {
                page: page.clone(),
                block: block.clone(),
                edits: vec![SectionEdit::Splice {
                    at,
                    delete: 0,
                    insert: key.to_string(),
                }],
            };
            self.failing.workspace.mutate(key).unwrap();
        }
        assert!(self.waits(), "the typing is still open");
    }

    fn waits(&self) -> bool {
        let inner = locked(&self.failing.workspace.inner);
        inner.workspace.typing_rests_in().is_some() || inner.workspace.typing_held().is_some()
    }

    fn row_page(&self, table: &BlockId) -> PageId {
        let mut inner = locked(&self.failing.workspace.inner);
        inner.workspace.row_page(table, &self.row).unwrap()
    }

    fn own(&self) -> BlockId {
        let mut inner = locked(&self.failing.workspace.inner);
        let views = inner.workspace.views(&self.template, 0, 10).unwrap();
        let shown = views.iter().find(|view| view.kind == BlockKind::Database);
        shown.unwrap().block.clone()
    }

    fn read(&self, page: &PageId) -> Vec<String> {
        read(&mut locked(&self.failing.workspace.inner).workspace, page)
    }

    fn undo(&self) {
        self.failing.workspace.undo().unwrap().unwrap();
    }

    fn row_text(&self) -> PageId {
        let page = self.row_page(&self.table);
        let add = Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: String::new(),
        };
        self.failing.workspace.mutate(add).unwrap();
        page
    }
}

#[test]
fn a_text_typed_on_a_template_stays_when_a_table_joins_it() {
    let joining = Joining::new("typing-joins");
    joining.types(&joining.template, "Ada");
    joining.joins().unwrap();
    assert!(!joining.waits());
    assert_eq!(joining.read(&joining.template), ["Ada"]);
    assert_ne!(joining.own(), joining.table);
    joining.undo();
    assert_eq!(joining.own(), joining.table);
    assert_eq!(joining.read(&joining.template), ["Ada"]);
    joining.undo();
    assert_eq!(joining.read(&joining.template), [""]);
}

#[test]
fn a_text_typed_on_the_page_of_a_row_joins_with_it_and_stays_where_it_was() {
    let joining = Joining::new("typing-row-joins");
    let page = joining.row_text();
    joining.types(&page, "Ada");
    joining.joins().unwrap();
    let copy = joining.row_page(&joining.own());
    assert_ne!(copy, page);
    assert_eq!(joining.read(&copy), ["Ada"]);
    assert_eq!(joining.read(&page), ["Ada"]);
    joining.undo();
    assert_eq!(joining.own(), joining.table);
    assert_eq!(joining.read(&page), ["Ada"]);
}

#[test]
fn a_draft_the_disk_refuses_is_not_lost_when_a_table_joins() {
    for on_a_row in [false, true] {
        let joining = Joining::new("typing-held-joins");
        let page = match on_a_row {
            true => joining.row_text(),
            false => joining.template.clone(),
        };
        joining.types(&page, "Ada");
        joining.failing.fail(Fails::PageWrites);
        assert_eq!(
            joining.joins(),
            Err(Error::Storage("the disk is full".into()))
        );
        assert_eq!(joining.own(), joining.table);
        assert_eq!(joining.read(&page), ["Ada"]);
        assert!(joining.waits());
        joining.failing.fail(Fails::Nothing);
        joining.joins().unwrap();
        assert_ne!(joining.own(), joining.table);
        assert_eq!(joining.read(&page), ["Ada"]);
        if on_a_row {
            assert_eq!(joining.read(&joining.row_page(&joining.own())), ["Ada"]);
        }
        joining.undo();
        assert_eq!(joining.own(), joining.table);
        assert_eq!(joining.read(&page), ["Ada"]);
    }
}
