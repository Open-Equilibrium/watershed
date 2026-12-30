#![allow(dead_code)]

pub mod change;

pub mod desk;
mod worker;

use std::path::PathBuf;

use liquid_core::{
    ActionId, Actor, AgentProfileId, AgentsAnswer, Allows, AppAsset, AppRuntime, Applied, AreaId,
    BlockId, Cell, ChartSetup, ChartSource, ChartValue, Created, Document, Entry, EntryQuery,
    Error, FieldId, FieldKind, Grant, GroupUnit, Layout, LineId, MemoryStore, Mutation, OptionId,
    Origin, PageId, PersonId, Place, Ran, Region, Request, RoleId, RoleSetup, RowId, RowQuery,
    RowsDeed, RowsShown, SectionEdit, Sensitive, Store, TabChange, Template, ViewId, Write,
};

pub use worker::{confinement, worker_program};

pub type Workspace = liquid_core::Workspace<MemoryStore>;

pub fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

pub fn region() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    }
}

pub fn workspace() -> Workspace {
    Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap()
}

pub fn apply<S: Store>(
    workspace: &mut liquid_core::Workspace<S>,
    mutation: Mutation,
) -> Result<Applied, Error> {
    workspace.apply(Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation,
    })
}

#[track_caller]
pub fn apply_as<S: Store>(
    workspace: &mut liquid_core::Workspace<S>,
    actor: &Actor,
    mutation: Mutation,
) -> Result<Applied, Error> {
    let actor = actor.clone();
    let origin = Origin::Cli;
    workspace.apply(Request {
        actor,
        origin,
        mutation,
    })
}

#[track_caller]
pub fn delete_page(w: &mut Workspace, page: &PageId) -> ActionId {
    let page = page.clone();
    apply(w, Mutation::DeletePage { page }).unwrap().action
}

#[track_caller]
pub fn delete_table(w: &mut Workspace, table: &BlockId) -> ActionId {
    let block = table.clone();
    apply(w, Mutation::DeleteTable { block }).unwrap().action
}

#[track_caller]
pub fn remove_row(w: &mut Workspace, table: &BlockId, row: &RowId) -> ActionId {
    let (block, row) = (table.clone(), row.clone());
    apply(w, Mutation::RemoveRow { block, row }).unwrap().action
}

#[track_caller]
pub fn set_formula(w: &mut Workspace, table: &BlockId, field: &FieldId, formula: &str) -> ActionId {
    let set = Mutation::SetFieldFormula {
        block: table.clone(),
        field: field.clone(),
        formula: formula.into(),
    };
    apply(w, set).unwrap().action
}

pub fn receive(w: &mut Workspace, other: &mut Workspace, document: &Document) {
    let chunks = |w: &mut Workspace| {
        let mut store = w.replace_store(MemoryStore::default());
        let chunks = store.chunks(document).unwrap();
        w.replace_store(store);
        chunks
    };
    let known = chunks(w);
    let new = chunks(other)
        .into_iter()
        .filter(|chunk| !known.contains(chunk));
    let writes: Vec<Write> = new
        .map(|chunk| Write::Append {
            document: document.clone(),
            chunk,
        })
        .collect();
    let mut store = w.replace_store(MemoryStore::default());
    store.migrate(&writes).unwrap();
    *w = Workspace::open(store).unwrap();
}

pub fn created<S: Store>(workspace: &mut liquid_core::Workspace<S>, mutation: Mutation) -> Created {
    apply(workspace, mutation).unwrap().created.unwrap()
}

pub fn tab_change(change: impl FnOnce(&mut TabChange)) -> Box<TabChange> {
    let mut changed = Box::default();
    change(&mut changed);
    changed
}

pub fn all() -> RowQuery {
    RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: usize::MAX,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

pub fn press_rows(w: &mut Workspace, table: &BlockId, rows: &[RowId], field: &FieldId) -> Vec<Ran> {
    let press = RowsDeed::Press {
        table: table.clone(),
        rows: rows.to_vec(),
        field: field.clone(),
    };
    let shown = RowsShown {
        query: all(),
        groups: Vec::new(),
    };
    let agents = AgentsAnswer {
        ask_above: rows.len(),
        agreed: None,
    };
    let done = w.change_together(&owner(), Origin::Ui, press, &shown, &agents);
    done.unwrap().ran
}

pub fn area(workspace: &mut Workspace, name: &str) -> AreaId {
    let Created::Area(area) = created(
        workspace,
        Mutation::CreateArea {
            id: None,
            name: name.into(),
        },
    ) else {
        panic!("an Area")
    };
    area
}

pub fn page(workspace: &mut Workspace, area: &AreaId, title: &str) -> PageId {
    let Created::Page(page) = created(
        workspace,
        Mutation::CreatePage {
            table: None,
            id: None,
            area: area.clone(),
            parent: None,
            title: title.into(),
        },
    ) else {
        panic!("a Page")
    };
    page
}

pub fn app_workspace() -> (Workspace, AreaId, PageId) {
    let (mut workspace, area, page) = private_page("Habits");
    run_apps(&mut workspace);
    (workspace, area, page)
}

pub fn run_apps(workspace: &mut Workspace) {
    workspace.set_app_runtime(AppRuntime {
        program: worker_program(),
        confinement: confinement(),
    });
}

pub fn private_page(title: &str) -> (Workspace, AreaId, PageId) {
    let mut workspace = workspace();
    let area = area(&mut workspace, "Private");
    let page = page(&mut workspace, &area, title);
    (workspace, area, page)
}

pub fn block(workspace: &mut Workspace, mutation: Mutation) -> (BlockId, ViewId) {
    let Created::Block { block, view } = created(workspace, mutation) else {
        panic!("a Block")
    };
    (block, view)
}

pub fn table(workspace: &mut Workspace, page: &PageId, name: &str) -> (BlockId, ViewId) {
    block(
        workspace,
        Mutation::AddDatabaseBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: name.into(),
            layout: Layout::Table,
        },
    )
}

pub fn section(
    workspace: &mut Workspace,
    page: &PageId,
    after: Option<&ViewId>,
    text: &str,
) -> (BlockId, ViewId) {
    block(
        workspace,
        Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: after.cloned(),
            text: text.into(),
        },
    )
}

pub fn paragraphs<S: Store>(
    workspace: &mut liquid_core::Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Option<Vec<String>> {
    let paragraphs = workspace.section(page, block).unwrap()?;
    Some(
        paragraphs
            .iter()
            .map(liquid_core::Paragraph::text)
            .collect(),
    )
}

pub fn splice(page: &PageId, block: &BlockId, at: usize, delete: usize, insert: &str) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Splice {
            at,
            delete,
            insert: insert.into(),
        }],
    }
}

pub fn field(workspace: &mut Workspace, table: &BlockId, name: &str, kind: FieldKind) -> FieldId {
    let Created::Field(field) = created(
        workspace,
        Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        },
    ) else {
        panic!("a field")
    };
    field
}

pub fn option(workspace: &mut Workspace, table: &BlockId, field: &FieldId, name: &str) -> OptionId {
    let Created::Option(option) = created(
        workspace,
        Mutation::AddOption {
            block: table.clone(),
            field: field.clone(),
            name: name.into(),
            color: 0,
        },
    ) else {
        panic!("an option")
    };
    option
}

pub fn row(workspace: &mut Workspace, table: &BlockId) -> RowId {
    let Created::Row(row) = created(
        workspace,
        Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    ) else {
        panic!("a row")
    };
    row
}

#[track_caller]
pub fn set_field_link(w: &mut Workspace, block: &BlockId, field: &FieldId, table: &BlockId) {
    let link = Mutation::SetFieldLink {
        block: block.clone(),
        field: field.clone(),
        table: Some(table.clone()),
    };
    apply(w, link).unwrap();
}

pub fn set_cell(
    workspace: &mut Workspace,
    table: &BlockId,
    row: &RowId,
    field: &FieldId,
    value: Cell,
) {
    apply(workspace, cell_change(table, row, field, value)).unwrap();
}

pub fn cell_change(table: &BlockId, row: &RowId, field: &FieldId, value: Cell) -> Mutation {
    Mutation::SetCell {
        block: table.clone(),
        row: row.clone(),
        field: field.clone(),
        value,
    }
}

pub fn create_app(w: &mut Workspace, page: &PageId, source: &str) -> (BlockId, ViewId) {
    block(
        w,
        Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files: std::collections::BTreeMap::from([("app.ts".into(), source.into())]),
        },
    )
}

pub fn png(width: u32, height: u32, more: &[u8]) -> Vec<u8> {
    let sizes = [width.to_be_bytes(), height.to_be_bytes()].concat();
    [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &sizes[..], more].concat()
}

pub fn asset(w: &mut Workspace, path: &str, bytes: &[u8]) -> AppAsset {
    let facts = w.app_runtime().unwrap().inspect(path, bytes).unwrap();
    w.keep_asset(facts, bytes).unwrap()
}

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let name = format!("liquid-core-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const UNREAD: &[u8] = b"unreadable";

pub fn unread(w: Workspace, area: &AreaId) -> (Workspace, Vec<u8>) {
    unread_document(w, &Document::Area(area.clone()))
}

pub fn unread_document(w: Workspace, document: &Document) -> (Workspace, Vec<u8>) {
    let mut store = w.into_store();
    let whole = store.chunks(document).unwrap();
    assert_eq!(store.replace(document, &whole, UNREAD.into()), Ok(Some(0)));
    (Workspace::open(store).unwrap(), whole.concat())
}

pub fn read_again(w: Workspace, area: &AreaId, whole: Vec<u8>) -> Workspace {
    let document = Document::Area(area.clone());
    let mut store = w.into_store();
    assert_eq!(
        store.replace(&document, &[UNREAD.into()], whole),
        Ok(Some(0))
    );
    Workspace::open(store).unwrap()
}

pub fn table_in_area(workspace: &mut Workspace, area: &AreaId, name: &str) -> BlockId {
    let Created::Table(table) = created(
        workspace,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: name.into(),
        },
    ) else {
        panic!("a Table")
    };
    table
}

pub fn role(w: &mut Workspace, grants: Vec<Grant>, sensitive: Vec<Sensitive>) -> RoleId {
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants,
        sensitive,
    };
    let Created::Role(role) = created(w, Mutation::CreateRole { setup }) else {
        panic!()
    };
    role
}

pub fn set_agent_role(w: &mut Workspace, role: RoleId) {
    apply(
        w,
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role,
        },
    )
    .unwrap();
}

pub fn allow_role(w: &mut Workspace, role: RoleId) {
    set_agent_role(w, role.clone());
    let grant = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
        profile: AgentProfileId::new("scribe"),
        role,
        area: None,
        expires: None,
    };
    apply(w, grant).unwrap();
}

pub fn told_in_proposals(w: &mut Workspace, actor: &Actor) -> String {
    let listed = w
        .cli(actor.clone(), "proposals", serde_json::json!({}))
        .unwrap()
        .0;
    listed[0]["description"].as_str().unwrap().to_owned()
}

pub fn allow_grant(
    w: &mut Workspace,
    thread: &str,
    template: Template,
    area: Option<AreaId>,
    expires: Option<i64>,
) {
    apply(
        w,
        Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: thread.into(),
            profile: AgentProfileId::new("scribe"),
            role: template.id(),
            area,
            expires,
        },
    )
    .unwrap();
}

pub fn scribe(w: &mut Workspace, template: Template) -> Actor {
    allow_grant(w, "t", template, None, None);
    w.agent_actor(
        "desk",
        "t",
        Some(&AgentProfileId::new("scribe")),
        &mut vec![],
    )
    .unwrap()
}

pub fn chart_block(w: &mut Workspace, page: &PageId) -> BlockId {
    block(
        w,
        Mutation::AddChartBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    )
    .0
}

pub fn chart(w: &mut Workspace, page: &PageId, source: ChartSource, value: ChartValue) -> BlockId {
    let id = chart_block(w, page);
    apply(w, set_chart(page, &id, source, value)).unwrap();
    id
}

pub fn set_chart(
    page: &PageId,
    block: &BlockId,
    source: ChartSource,
    value: ChartValue,
) -> Mutation {
    Mutation::SetChart {
        page: page.clone(),
        block: block.clone(),
        setup: ChartSetup {
            kind: liquid_core::ChartKind::Bar,
            source: Some(source),
            value,
            ..Default::default()
        },
    }
}

pub fn calculation(w: &mut Workspace, page: &PageId) -> (BlockId, LineId) {
    let block = block(
        w,
        Mutation::AddCalculationBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    )
    .0;
    let lines = w.calculation(page, &block).unwrap().unwrap().lines;
    assert_eq!(lines.len(), 1);
    let id = lines[0].id.clone();
    (block, id)
}

pub const READ: Allows = Allows {
    read: true,
    comment: false,
    propose: false,
    apply: false,
    approve: false,
    manage: false,
};

pub const EDIT: Allows = Allows {
    apply: true,
    ..READ
};

pub const SUGGEST: Allows = Allows {
    propose: true,
    ..READ
};

pub fn table_id(w: &mut Workspace, name: &str) -> BlockId {
    table_id_of(w, name).expect("a Table with that name")
}

pub fn table_id_of(w: &mut Workspace, name: &str) -> Option<BlockId> {
    w.tables()
        .unwrap()
        .into_iter()
        .find(|table| table.name == name)
        .map(|table| table.id)
}

pub fn entries<S: Store>(w: &mut liquid_core::Workspace<S>) -> Vec<Entry> {
    let query = EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 10,
    };
    w.entries(&query).unwrap().entries
}

pub fn texts(workspace: &mut Workspace, page: &PageId) -> Vec<Vec<String>> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| match view.kind {
            liquid_core::BlockKind::Section => paragraphs(workspace, page, &view.block).unwrap(),
            kind => vec![format!("{kind:?}")],
        })
        .collect()
}

pub fn give_ids(w: &mut Workspace, table: &BlockId, prefix: &str) -> FieldId {
    let Created::Field(field) = created(w, id_field(table, prefix)) else {
        panic!("a field")
    };
    field
}

pub fn id_field(table: &BlockId, prefix: &str) -> Mutation {
    Mutation::AddIdField {
        block: table.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: prefix.into(),
        numbers: None,
    }
}

pub struct Random(u64);

impl Random {
    pub fn of(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).max(1))
    }

    pub fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    pub fn one<'a, T>(&mut self, among: &'a [T]) -> &'a T {
        &among[self.below(among.len())]
    }

    pub fn some(&mut self, among: &[usize], most: usize) -> Vec<usize> {
        let mut left = among.to_vec();
        let count = (1 + self.below(most)).min(left.len());
        (0..count)
            .map(|_| left.swap_remove(self.below(left.len())))
            .collect()
    }
}

pub fn file(w: &mut Workspace, name: &str) -> liquid_core::Media {
    let mut upload = w.begin_upload(&owner(), 3).unwrap();
    w.upload(&mut upload, b"123").unwrap();
    liquid_core::Media {
        name: name.into(),
        media_type: "text/plain".into(),
        attachment: w.finish_upload(upload).unwrap().id,
        size: 3,
    }
}
