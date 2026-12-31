#![allow(dead_code)]

pub mod change;

pub mod desk;
mod worker;

use std::path::PathBuf;

use liquid_core::{
    ActionId, Actor, AgentProfileId, AgentsAnswer, Allows, AppAsset, AppRuntime, Applied, AreaId,
    Assign, Assignee, AutomationId, AutomationSetup, AutomationStep, BlockId, Cell, ChartSetup,
    ChartSource, ChartValue, Created, Document, Entry, EntryQuery, Error, FieldChange, FieldId,
    FieldKind, Filter, Grant, GroupUnit, Layout, LineId, LineSetup, LineStyle, Match, MemoryStore,
    ModelPick, Mutation, NewThread, NumberFormat, OptionId, Origin, PageId, PersonId, Place, Ran,
    Region, Request, Restored, RoleId, RoleSetup, RowId, RowQuery, RowsDeed, RowsShown,
    SectionEdit, Sensitive, Sort, Step, Store, TabChange, Target, Template, ThreadPermissions,
    Trigger, ViewId, Write,
};

pub use worker::worker_program;

macro_rules! id_of {
    ($kind:ident, $created:expr) => {
        match $created {
            liquid_core::Created::$kind(id) => id,
            other => panic!("{other:?}"),
        }
    };
}
pub(crate) use id_of;

pub type Workspace = liquid_core::Workspace<MemoryStore>;

pub trait SendStart {
    fn send_start(&mut self, id: &str, thread: &str, over: Option<&str>) -> Result<bool, Error>;
}

impl<S: Store> SendStart for liquid_core::Workspace<S> {
    fn send_start(&mut self, id: &str, thread: &str, over: Option<&str>) -> Result<bool, Error> {
        self.send_order(&[id.to_owned()], thread, over, None)
    }
}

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

pub fn german() -> Region {
    Region {
        decimal: ',',
        group: '.',
        day_first: true,
        currency: "EUR".into(),
        language: "de".into(),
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
    workspace.apply(request_by(&owner(), Origin::Ui, mutation))
}

pub fn request_by(actor: &Actor, origin: Origin, mutation: Mutation) -> Request {
    Request {
        actor: actor.clone(),
        origin,
        mutation,
    }
}

#[track_caller]
pub fn apply_as<S: Store>(
    workspace: &mut liquid_core::Workspace<S>,
    actor: &Actor,
    mutation: Mutation,
) -> Result<Applied, Error> {
    workspace.apply(request_by(actor, Origin::Cli, mutation))
}

#[track_caller]
pub fn delete_page(w: &mut Workspace, page: &PageId) -> ActionId {
    let page = page.clone();
    apply(w, Mutation::DeletePage { page }).unwrap().action
}

#[track_caller]
pub fn delete_table(w: &mut Workspace, table: &BlockId) -> ActionId {
    apply(w, table_deletion(table)).unwrap().action
}

#[track_caller]
pub fn remove_row(w: &mut Workspace, table: &BlockId, row: &RowId) -> ActionId {
    apply(w, row_removal(table, row)).unwrap().action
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

pub fn devices(w: Workspace) -> [Workspace; 2] {
    let store = w.into_store();
    [store.clone(), store].map(|store| Workspace::open(store).unwrap())
}

pub fn exchange(a: &mut Workspace, b: &mut Workspace, docs: impl IntoIterator<Item = Document>) {
    for doc in docs {
        receive(a, b, &doc);
        receive(b, a, &doc);
    }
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

pub fn filter(field: &FieldId, matches: Match) -> Filter {
    Filter {
        field: field.clone(),
        matches,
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

pub fn sorted_by(field: &FieldId, descending: bool) -> Sort {
    Sort {
        field: field.clone(),
        descending,
    }
}

pub fn area(workspace: &mut Workspace, name: &str) -> AreaId {
    let create = Mutation::CreateArea {
        id: None,
        name: name.into(),
    };
    self::id_of!(Area, created(workspace, create))
}

pub fn new_page(area: &AreaId, parent: Option<&PageId>, title: &str) -> Mutation {
    Mutation::CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
    }
}

pub fn page(workspace: &mut Workspace, area: &AreaId, title: &str) -> PageId {
    self::id_of!(Page, created(workspace, new_page(area, None, title)))
}

pub fn page_from(area: &AreaId, template: &PageId) -> Mutation {
    Mutation::CreatePageFrom {
        id: None,
        area: area.clone(),
        parent: None,
        template: template.clone(),
        title: None,
    }
}

pub fn page_step(template: &PageId, area: &AreaId, row: bool) -> Step {
    Step::CreatePage {
        template: template.clone(),
        area: area.clone(),
        parent: None,
        title: None,
        row,
    }
}

pub fn app_workspace() -> (Workspace, AreaId, PageId) {
    let (mut workspace, area, page) = private_page("Habits");
    run_apps(&mut workspace);
    (workspace, area, page)
}

pub fn run_apps(workspace: &mut Workspace) {
    workspace.set_app_runtime(AppRuntime {
        program: worker_program(),
        confinement: liquid_app_runtime::Confinement::SYSTEM,
    });
}

pub fn duplicate_page(page: &PageId, template: bool) -> Mutation {
    Mutation::DuplicatePage {
        id: None,
        page: page.clone(),
        template,
    }
}

pub fn private_page(title: &str) -> (Workspace, AreaId, PageId) {
    let mut workspace = workspace();
    let area = area(&mut workspace, "Private");
    let page = page(&mut workspace, &area, title);
    (workspace, area, page)
}

pub fn create_page(area: &AreaId, parent: Option<&PageId>, title: &str) -> Mutation {
    Mutation::CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
    }
}

pub fn add_section(page: &PageId, after: Option<&ViewId>, text: &str) -> Mutation {
    Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: after.cloned(),
        text: text.into(),
    }
}

pub fn rename_page(page: &PageId, title: &str) -> Mutation {
    Mutation::RenamePage {
        page: page.clone(),
        title: title.into(),
    }
}

pub fn block(workspace: &mut Workspace, mutation: Mutation) -> (BlockId, ViewId) {
    let Created::Block { block, view } = created(workspace, mutation) else {
        panic!("a Block")
    };
    (block, view)
}

pub fn new_section(page: &PageId, text: &str) -> Mutation {
    Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: text.into(),
    }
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

pub fn show_table(page: &PageId, table: &BlockId) -> Mutation {
    Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    }
}

pub fn first_field(w: &mut Workspace, table: &BlockId) -> FieldId {
    w.database(table).unwrap().unwrap().fields[0].id.clone()
}

#[track_caller]
pub fn titled(w: &mut Workspace, table: &BlockId, title: &str) -> RowId {
    let row = row(w, table);
    let first = first_field(w, table);
    set_cell(w, table, &row, &first, Cell::Text(title.into()));
    row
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

pub fn remove_view(page: &PageId, view: &ViewId) -> Mutation {
    Mutation::RemoveView {
        page: page.clone(),
        view: view.clone(),
    }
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

pub fn section_edit(page: &PageId, block: &BlockId, edit: SectionEdit) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![edit],
    }
}

pub fn letters(at: usize, delete: usize, insert: &str) -> SectionEdit {
    SectionEdit::Splice {
        at,
        delete,
        insert: insert.into(),
    }
}

pub fn splice(page: &PageId, block: &BlockId, at: usize, delete: usize, insert: &str) -> Mutation {
    section_edit(page, block, letters(at, delete, insert))
}

pub fn new_field(block: &BlockId, name: &str, kind: FieldKind) -> Mutation {
    Mutation::AddField {
        block: block.clone(),
        place: Place::Last,
        name: name.into(),
        kind,
    }
}

pub fn field(workspace: &mut Workspace, table: &BlockId, name: &str, kind: FieldKind) -> FieldId {
    self::id_of!(Field, created(workspace, new_field(table, name, kind)))
}

pub fn remove_field(block: &BlockId, field: &FieldId) -> Mutation {
    Mutation::RemoveField {
        block: block.clone(),
        field: field.clone(),
    }
}

pub fn formula_change(block: &BlockId, field: &FieldId, formula: &str) -> Mutation {
    Mutation::SetFieldFormula {
        block: block.clone(),
        field: field.clone(),
        formula: formula.into(),
    }
}

pub fn option(workspace: &mut Workspace, table: &BlockId, field: &FieldId, name: &str) -> OptionId {
    let create = Mutation::AddOption {
        block: table.clone(),
        field: field.clone(),
        name: name.into(),
        color: 0,
    };
    self::id_of!(Option, created(workspace, create))
}

pub fn rename_field(block: &BlockId, field: &FieldId, name: &str) -> Mutation {
    Mutation::RenameField {
        block: block.clone(),
        field: field.clone(),
        name: name.into(),
    }
}

pub fn kind_change(block: &BlockId, field: &FieldId, kind: FieldKind) -> Mutation {
    Mutation::SetFieldKind {
        block: block.clone(),
        field: field.clone(),
        kind,
        several: false,
    }
}

pub fn field_change(field: &FieldId, name: &str, kind: FieldKind) -> FieldChange {
    FieldChange {
        field: field.clone(),
        added: false,
        name: name.into(),
        kind,
        several: false,
        format: NumberFormat::default(),
        link: None,
        formula: String::new(),
        found: true,
    }
}

pub fn new_row(block: &BlockId, cells: Vec<(FieldId, Cell)>) -> Mutation {
    Mutation::AddRow {
        block: block.clone(),
        place: Place::Last,
        cells,
    }
}

pub fn row(workspace: &mut Workspace, table: &BlockId) -> RowId {
    row_with(workspace, table, Vec::new())
}

pub fn row_with(w: &mut Workspace, table: &BlockId, cells: Vec<(FieldId, Cell)>) -> RowId {
    self::id_of!(Row, created(w, new_row(table, cells)))
}

#[track_caller]
pub fn set_field_link(w: &mut Workspace, block: &BlockId, field: &FieldId, table: &BlockId) {
    apply(w, link_change(block, field, table)).unwrap();
}

pub fn link_change(block: &BlockId, field: &FieldId, table: &BlockId) -> Mutation {
    Mutation::SetFieldLink {
        block: block.clone(),
        field: field.clone(),
        table: Some(table.clone()),
    }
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

pub fn filled_row(w: &mut Workspace, table: &BlockId, field: &FieldId, value: Cell) -> RowId {
    let row = row(w, table);
    set_cell(w, table, &row, field, value);
    row
}

pub fn cell_change(table: &BlockId, row: &RowId, field: &FieldId, value: Cell) -> Mutation {
    Mutation::SetCell {
        block: table.clone(),
        row: row.clone(),
        field: field.clone(),
        value,
    }
}

pub fn place_row(block: &BlockId, row: &RowId, place: Place<RowId>) -> Mutation {
    Mutation::MoveRow {
        block: block.clone(),
        row: row.clone(),
        place,
        group: None,
        from: None,
        sub: None,
    }
}

pub fn moved_rows(from: &BlockId, rows: Vec<RowId>, to: &BlockId) -> Mutation {
    Mutation::MoveRows {
        from: from.clone(),
        rows,
        to: to.clone(),
        fields: Vec::new(),
        apart: false,
    }
}

pub fn row_removal(block: &BlockId, row: &RowId) -> Mutation {
    Mutation::RemoveRow {
        block: block.clone(),
        row: row.clone(),
    }
}

pub fn view_tables(page: &PageId, view: &ViewId, tables: Vec<BlockId>) -> Mutation {
    Mutation::SetViewTables {
        page: page.clone(),
        view: view.clone(),
        tables,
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

pub fn bind_app(page: &PageId, block: &BlockId, alias: &str, table: &BlockId) -> Mutation {
    Mutation::BindAppConnection {
        page: page.clone(),
        block: block.clone(),
        alias: alias.into(),
        table: table.clone(),
    }
}

pub fn copy_block(page: &PageId, source: &PageId, view: &ViewId) -> Mutation {
    Mutation::CopyBlock {
        page: page.clone(),
        after: None,
        source: source.clone(),
        view: view.clone(),
    }
}

pub fn png(width: u32, height: u32, more: &[u8]) -> Vec<u8> {
    let sizes = [width.to_be_bytes(), height.to_be_bytes()].concat();
    [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &sizes[..], more].concat()
}

pub fn asset(w: &mut Workspace, path: &str, bytes: &[u8]) -> AppAsset {
    let facts = w.app_runtime().unwrap().inspect(path, bytes).unwrap();
    w.keep_asset(facts, bytes).unwrap()
}

pub fn table_of(root: &std::path::Path, name: &str) -> liquid_core::SourceTable {
    let file = liquid_core::read_source(root, name).unwrap();
    let liquid_core::Shown::Table(table) = file.shown else {
        panic!("a table")
    };
    table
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

pub fn table_deletion(block: &BlockId) -> Mutation {
    Mutation::DeleteTable {
        block: block.clone(),
    }
}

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

pub fn duplicate_table(page: &PageId, table: &BlockId, name: &str) -> Mutation {
    Mutation::DuplicateTable {
        id: None,
        page: page.clone(),
        after: None,
        table: table.clone(),
        name: name.into(),
        tabs: Vec::new(),
    }
}

pub fn move_to_area(w: &mut Workspace, table: &BlockId) {
    apply(
        w,
        Mutation::MoveTable {
            block: table.clone(),
            parent: None,
            place: liquid_core::Place::Last,
        },
    )
    .unwrap();
}

pub fn table_in_area(workspace: &mut Workspace, area: &AreaId, name: &str) -> BlockId {
    let create = Mutation::CreateTable {
        id: None,
        area: area.clone(),
        name: name.into(),
    };
    self::id_of!(Table, created(workspace, create))
}

pub fn titled_table(w: &mut Workspace, area: &AreaId, name: &str) -> (BlockId, FieldId) {
    let table = table_in_area(w, area, name);
    let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    (table, title)
}

pub fn grant(target: Target, allows: Allows) -> Grant {
    Grant { target, allows }
}

pub fn role(w: &mut Workspace, grants: Vec<Grant>, sensitive: Vec<Sensitive>) -> RoleId {
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants,
        sensitive,
    };
    self::id_of!(Role, created(w, Mutation::CreateRole { setup }))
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

pub fn notify(message: &str) -> Step {
    let message = message.into();
    Step::Notify { message }
}

pub fn rule(
    name: &str,
    trigger: Trigger,
    steps: Vec<impl Into<AutomationStep>>,
) -> Box<AutomationSetup> {
    Box::new(AutomationSetup {
        name: name.into(),
        trigger: Some(trigger),
        conditions: Vec::new(),
        steps: steps.into_iter().map(Into::into).collect(),
        outside: false,
    })
}

pub fn automate(w: &mut Workspace, setup: Box<AutomationSetup>) -> AutomationId {
    self::id_of!(Automation, created(w, Mutation::CreateAutomation { setup }))
}

pub fn switch_on(automation: &AutomationId) -> Mutation {
    Mutation::SetAutomationOn {
        automation: automation.clone(),
        on: true,
    }
}

pub fn role_change(automation: &AutomationId, role: RoleId) -> Mutation {
    Mutation::SetAutomationRole {
        automation: automation.clone(),
        role,
    }
}

pub fn new_thread() -> NewThread {
    NewThread {
        root: "/code/acme-api".into(),
        project: "acme-api".into(),
        model: ModelPick {
            instance: "claude".into(),
            model: "opus".into(),
            options: Vec::new(),
            toggles: Vec::new(),
        },
        permissions: ThreadPermissions::Supervised,
        access: None,
        ask_access: false,
        together: false,
    }
}

pub fn assign(computer: &str, task: &str) -> Step {
    Step::Assign(Box::new(Assign {
        host: "desk".into(),
        host_name: computer.into(),
        to: Assignee::Thread(Box::new(new_thread())),
        task: task.into(),
        field: None,
    }))
}

pub fn assign_of(setup: &mut AutomationSetup) -> &mut Assign {
    match &mut setup.steps[0].act {
        Step::Assign(assign) => assign,
        _ => panic!("an assignment"),
    }
}

pub fn thread_of(setup: &mut AutomationSetup) -> &mut NewThread {
    match &mut assign_of(setup).to {
        Assignee::Thread(thread) => thread,
        _ => panic!("a new thread"),
    }
}

pub fn line_change(page: &PageId, block: &BlockId, line: &LineId, setup: LineSetup) -> Mutation {
    Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line: line.clone(),
        setup,
    }
}

pub fn plain_line(label: &str, formula: &str) -> LineSetup {
    LineSetup {
        label: label.into(),
        formula: formula.into(),
        style: LineStyle::Plain,
    }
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
    let setup = ChartSetup {
        kind: liquid_core::ChartKind::Bar,
        source: Some(source),
        value,
        ..Default::default()
    };
    chart_change(page, block, setup)
}

pub fn chart_change(page: &PageId, block: &BlockId, setup: ChartSetup) -> Mutation {
    Mutation::SetChart {
        page: page.clone(),
        block: block.clone(),
        setup,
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

pub fn newest(limit: usize) -> EntryQuery {
    EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit,
    }
}

pub fn entries<S: Store>(w: &mut liquid_core::Workspace<S>) -> Vec<Entry> {
    w.entries(&newest(10)).unwrap().entries
}

pub fn versions(w: &mut Workspace, page: &PageId) -> Vec<ActionId> {
    let query = EntryQuery {
        page: Some(page.clone()),
        limit: 500,
        ..EntryQuery::default()
    };
    let listed = w.entries(&query).unwrap().entries.into_iter();
    let mut found: Vec<ActionId> = listed
        .filter_map(|entry| entry.actions.first().cloned())
        .collect();
    found.retain(|at| match w.version_documents(page, at, &[]) {
        Err(Error::NotFound | Error::Purged) => false,
        read => read.map(|_| true).unwrap(),
    });
    found
}

pub fn differs(w: &mut Workspace, page: &PageId, to: &ActionId) -> (bool, bool) {
    let mut part = |fields| match w.restore_told(&owner(), (page, to), fields, None) {
        Ok(Restored::Asks(told)) => !told.changes.is_empty() || told.arranged,
        Err(Error::NotFound) => false,
        other => panic!("{other:?}"),
    };
    (part(false), part(true))
}

pub fn latest(w: &mut Workspace) -> ActionId {
    w.history(None, 1).unwrap().remove(0).id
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

pub fn several_change(block: &BlockId, field: &FieldId, several: bool) -> Mutation {
    Mutation::SetFieldSeveral {
        block: block.clone(),
        field: field.clone(),
        several,
        rest: None,
    }
}

pub fn give_ids(w: &mut Workspace, table: &BlockId, prefix: &str) -> FieldId {
    self::id_of!(Field, created(w, id_field(table, prefix)))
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
