use automerge::AutoSerde;

use super::{apply, created, new_page};
use crate::template::{Copied, CopiedPart, Definition};
use crate::template_brought::Becomes;
use crate::template_read::Threads;
use crate::workspace::Written;
use crate::{
    Access, Assign, Assignee, AutomationSetup, BlockId, BlockKind, ConversationThread, Created,
    Document, Error, FieldId, FieldKind, Found, MemoryStore, ModelPick, Mutation, NewThread,
    PageId, PersonId, Place, RoleSetup, RowId, Step, ThreadPermissions, Trigger, Worker, Workspace,
};

const PRIVATE: &str = "private-";

struct Desk {
    w: Workspace<MemoryStore>,
    page: PageId,
    table: BlockId,
    row: RowId,
}

fn private(name: &str) -> String {
    format!("{PRIVATE}{name}")
}

impl Desk {
    fn field(&mut self, name: &str, kind: FieldKind) -> FieldId {
        let field = Mutation::AddField {
            block: self.table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        match created(&mut self.w, field) {
            Created::Field(field) => field,
            other => panic!("a field, not {other:?}"),
        }
    }

    fn definition(&mut self, threads: Threads) -> Definition {
        let with = Copied {
            pages: true,
            tables: vec![CopiedPart {
                part: self.table.clone(),
                rows: true,
            }],
            apps: Vec::new(),
        };
        let id = PageId::new().unwrap();
        let becomes = Becomes::Template(None);
        self.w
            .read_definition(&self.page.clone(), &with, threads, id, &becomes)
            .unwrap()
    }
}

fn desk() -> Desk {
    let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let table = Mutation::AddDatabaseBlock {
        page: page.clone(),
        after: None,
        name: "Tickets".into(),
        layout: crate::Layout::Table,
        id: None,
    };
    let Created::Block { block: table, .. } = created(&mut w, table) else {
        panic!("a Table")
    };
    let row = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(&mut w, row) else {
        panic!("a row")
    };
    let mut desk = Desk {
        w,
        page,
        table,
        row,
    };
    let button = desk.field("Assign", FieldKind::Button);
    let agent = desk.field("Agent", FieldKind::Agent);
    let role = Mutation::CreateRole {
        setup: RoleSetup {
            name: private("role"),
            grants: Vec::new(),
            sensitive: Vec::new(),
        },
    };
    let Created::Role(role) = created(&mut desk.w, role) else {
        panic!("a Role")
    };
    let (page, table) = (desk.page.clone(), desk.table.clone());
    let thread = ConversationThread {
        address: Some(private("address")),
        environment: private("environment"),
        thread: private("thread"),
        title: private("title"),
    };
    let assign = Assign {
        host: private("host"),
        host_name: private("host-name"),
        to: Assignee::Thread(Box::new(NewThread {
            root: private("root"),
            project: private("project"),
            model: ModelPick {
                instance: private("instance"),
                model: private("model"),
                options: vec![(private("option"), private("value"))],
                toggles: vec![private("toggle")],
            },
            permissions: ThreadPermissions::FullAccess,
            access: Some(Access {
                role: role.clone(),
                area: None,
            }),
            ask_access: false,
            together: false,
        })),
        task: "Work on it.".into(),
        field: None,
    };
    let setup = AutomationSetup {
        name: "Assign a ticket".into(),
        trigger: Some(Trigger::Clicked(table.clone(), button)),
        conditions: Vec::new(),
        steps: vec![Step::Assign(Box::new(assign)).into()],
        outside: false,
    };
    let setup = Box::new(setup);
    let Created::Automation(automation) =
        created(&mut desk.w, Mutation::CreateAutomation { setup })
    else {
        panic!("an Automation")
    };
    for mutation in [
        Mutation::SetAutomationRole {
            automation,
            role: role.clone(),
        },
        Mutation::AddConversationBlock {
            page: page.clone(),
            after: None,
            id: None,
            conversation: Some(thread),
        },
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "Read this first.".into(),
            id: None,
        },
        Mutation::ProtectTable {
            table: table.clone(),
            roles: vec![role.clone()],
        },
        Mutation::ProtectPage {
            page,
            roles: vec![role],
        },
    ] {
        apply(&mut desk.w, mutation).unwrap();
    }
    let worker = Worker {
        host: private("worker-host"),
        host_name: private("worker-host-name"),
        thread: private("worker-thread"),
        agent: None,
        message: private("message"),
        shared: false,
        rows: 0,
    };
    let row = desk.row.clone();
    let (doc, index) = desk.w.database_index(&table).unwrap();
    crate::database::set_worker(doc, index, &table, &row, &agent, &worker).unwrap();
    desk
}

fn written(parts: &Definition) -> String {
    let mut all = String::new();
    let pages = parts.pages.iter().map(|part| &part.doc);
    let tables = parts.tables.iter().map(|part| &part.doc);
    for doc in pages.chain(tables) {
        all.push_str(&serde_json::to_string(&AutoSerde::from(doc)).unwrap());
    }
    for part in &parts.automations {
        all.push_str(&serde_json::to_string(&part.setup).unwrap());
        all.push_str(part.role.as_str());
    }
    all
}

#[test]
fn a_definition_takes_nothing_private_along() {
    let mut desk = desk();
    let setup = desk.w.automations().unwrap().remove(0);
    let role = setup.role;
    let kept = written(&desk.definition(Threads::Kept));
    assert!(kept.contains(&private("thread")), "a plain copy keeps it");
    let parts = desk.definition(Threads::LeftOut);
    assert_eq!((parts.tables.len(), parts.automations.len()), (1, 1));
    let [page] = &parts.pages[..] else {
        panic!("the Page")
    };
    let views = crate::order::Order::read(&page.doc).window(0, usize::MAX);
    let kinds: Vec<_> = views.iter().map(|view| view.kind.clone()).collect();
    assert_eq!(kinds.len(), 3);
    assert!(kinds.contains(&BlockKind::Database) && kinds.contains(&BlockKind::Conversation));
    assert!(written(&parts).contains("Read this first."));
    let written = written(&parts);
    assert!(written.contains("Assign a ticket") && written.contains("Work on it."));
    assert!(!written.contains(PRIVATE), "{written}");
    assert!(!written.contains(role.as_str()), "{written}");
    let source = desk.w.doc(&Document::Table(desk.table.clone())).unwrap();
    let source = serde_json::to_string(&AutoSerde::from(&*source)).unwrap();
    assert!(source.contains(&private("worker-thread")));
}

#[test]
fn deleting_a_template_takes_only_what_search_holds_out_of_it() {
    let mut desk = desk();
    let with = Copied {
        pages: true,
        tables: vec![CopiedPart {
            part: desk.table.clone(),
            rows: true,
        }],
        apps: Vec::new(),
    };
    let save = Mutation::DuplicatePage {
        page: desk.page.clone(),
        template: true,
        with,
        id: None,
    };
    let Created::Page(template) = created(&mut desk.w, save) else {
        panic!("a template")
    };
    let rows = |written: Written| {
        let gone = written.index.into_iter();
        gone.filter(|write| write.found == Found::Row).count()
    };
    assert_eq!(rows(desk.w.write_delete_page(&template).unwrap()), 0);
    assert_eq!(rows(desk.w.write_delete_table(&desk.table).unwrap()), 1);
}

#[test]
fn a_refusal_names_how_many_of_the_chosen_pages_start_again_at_once() {
    let refusal = |blocks: Vec<usize>| match crate::page_template::fits(blocks) {
        Err(Error::Refused(text)) => Some(text),
        fits => fits.map(|()| None).unwrap(),
    };
    let fitting = [vec![], vec![5_000], vec![20; 100], vec![200; 10]];
    for blocks in fitting {
        assert_eq!(refusal(blocks), None);
    }
    let refused = [
        (vec![20; 101], "At most 100 of these Pages at once."),
        (vec![1; 5_000], "At most 100 of these Pages at once."),
        (
            vec![200; 500],
            "At most 10 of these Pages at once: each has 200 Blocks.",
        ),
        (
            vec![21; 100],
            "At most 95 of these Pages at once: each has 21 Blocks.",
        ),
        (
            vec![200, 200, 1_700],
            "At most 2 of these Pages at once: together they have more than 2,000 Blocks.",
        ),
        (
            vec![20, 5_000],
            "At most 1 of these Pages at once: together they have more than 2,000 Blocks.",
        ),
    ];
    for (blocks, told) in refused {
        assert_eq!(refusal(blocks).as_deref(), Some(told));
    }
}
