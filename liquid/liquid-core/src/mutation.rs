use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    ActionId, AgentProfileId, AreaId, AttachmentId, AutomationId, AutomationSetup, BlockId,
    CommentId, FieldId, Layout, OptionId, PageId, PersonId, RowId, TabId, TabSetup, ViewId,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Actor {
    Person(PersonId),
    Automation(AutomationId),
    Agent {
        profile: AgentProfileId,
        for_person: PersonId,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host_name: String,
        thread: String,
    },
    App {
        app: BlockId,
        caller: Box<Actor>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    Ui,
    Api,
    Automation,
    Cli,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextStyle {
    Paragraph,
    Heading(u8),
    Bullet,
    Numbered,
    Todo { done: bool },
    Quote,
    Toggle { open: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldKind {
    Text,
    Number,
    Select,
    Date,
    Checkbox,
    File,
    Formula,
    Button,
    Link,
    Agent,
    Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
    Select(OptionId),
    Options(Vec<OptionId>),
    Date(String),
    Checkbox(bool),
    Files(Vec<crate::Media>),
    Links(Vec<crate::RowId>),
    Agent(Box<crate::Worker>),
    Id(crate::NumberedId),
}

impl Cell {
    pub(crate) fn shares_id(&self) -> bool {
        matches!(self, Cell::Id(id) if id.shared)
    }

    pub(crate) fn held_bytes(&self) -> usize {
        let ids = |many: usize| many * (size_of::<String>() + crate::database::ID_BYTES);
        match self {
            Cell::Empty | Cell::Number(_) | Cell::Checkbox(_) | Cell::Id(_) => 0,
            Cell::Text(text) | Cell::Date(text) => text.len(),
            Cell::Select(_) => crate::database::ID_BYTES,
            Cell::Options(options) => ids(options.len()),
            Cell::Links(rows) => ids(rows.len()),
            Cell::Files(files) => files.len() * size_of::<crate::Media>(),
            Cell::Agent(_) => size_of::<crate::Worker>(),
        }
    }

    pub(crate) fn text(&self, field: &crate::Field) -> String {
        match self {
            Cell::Select(option) => field
                .options
                .iter()
                .find(|shown| &shown.id == option)
                .map(|shown| shown.name.clone())
                .unwrap_or_default(),
            Cell::Options(options) => crate::values::join_names(field.names_of(options)),
            cell => cell.plain_text(),
        }
    }

    pub(crate) fn plain_text(&self) -> String {
        match self {
            Cell::Empty | Cell::Select(_) | Cell::Options(_) | Cell::Links(_) => String::new(),
            Cell::Text(text) | Cell::Date(text) => text.clone(),
            Cell::Number(number) => number.to_string(),
            Cell::Checkbox(done) => {
                if *done {
                    "x".into()
                } else {
                    String::new()
                }
            }
            Cell::Files(files) => files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            Cell::Agent(worker) => worker.label().to_owned(),
            Cell::Id(id) => id.to_string(),
        }
    }

    pub(crate) fn told_apart_from(&self, before: &Cell) -> &'static str {
        match (before, self) {
            (Cell::Files(_), Cell::Files(_)) => "new file",
            (Cell::Links(_), Cell::Links(_)) => "other rows",
            (Cell::Agent(was), Cell::Agent(is)) => {
                if (&was.host, &was.thread) == (&is.host, &is.thread) {
                    "asked again"
                } else {
                    "other thread"
                }
            }
            _ => "changed",
        }
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) => true,
            (Self::Text(a), Self::Text(b)) | (Self::Date(a), Self::Date(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a.to_bits() == b.to_bits(),
            (Self::Select(a), Self::Select(b)) => a == b,
            (Self::Options(a), Self::Options(b)) => a == b,
            (Self::Checkbox(a), Self::Checkbox(b)) => a == b,
            (Self::Files(a), Self::Files(b)) => a == b,
            (Self::Links(a), Self::Links(b)) => a == b,
            (Self::Agent(a), Self::Agent(b)) => a == b,
            (Self::Id(a), Self::Id(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Cell {}

impl std::hash::Hash for Cell {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Self::Text(text) | Self::Date(text) => text.hash(state),
            Self::Number(number) => number.to_bits().hash(state),
            Self::Select(option) => option.hash(state),
            Self::Options(options) => options.hash(state),
            Self::Checkbox(ticked) => ticked.hash(state),
            Self::Links(rows) => rows.hash(state),
            Self::Files(files) => files.iter().for_each(|file| file.name.hash(state)),
            Self::Id(id) => id.number.hash(state),
            Self::Empty | Self::Agent(_) => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValueChange {
    pub field: FieldId,
    pub add: Cell,
    pub remove: Cell,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regroup {
    pub field: FieldId,
    pub value: Cell,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Cell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place<T> {
    First,
    After(T),
    Last,
}

fn stored_place<'de, D, T>(deserializer: D) -> Result<Place<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored<T> {
        Place(Place<T>),
        After(Option<T>),
    }
    Ok(match Stored::deserialize(deserializer)? {
        Stored::Place(place) => place,
        Stored::After(after) => after.map_or(Place::First, Place::After),
    })
}

impl<T> Place<T> {
    pub(crate) fn as_ref(&self) -> Place<&T> {
        match self {
            Self::First => Place::First,
            Self::After(after) => Place::After(after),
            Self::Last => Place::Last,
        }
    }

    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> Place<U> {
        match self {
            Self::First => Place::First,
            Self::After(after) => Place::After(change(after)),
            Self::Last => Place::Last,
        }
    }
}

pub(crate) type Cells = Vec<(FieldId, Cell)>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mutation {
    CreateArea {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<AreaId>,
    },
    RenameArea {
        area: AreaId,
        name: String,
    },
    RenameWorkspace {
        name: String,
    },
    SetWorkspaceIcon {
        icon: String,
    },
    CreatePage {
        area: AreaId,
        parent: Option<PageId>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<PageId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        table: Option<ViewId>,
    },
    RenamePage {
        page: PageId,
        title: String,
    },
    SetPageIcon {
        page: PageId,
        icon: String,
    },
    AddSource {
        area: AreaId,
        parent: Option<PageId>,
        name: String,
        kind: crate::SourceKind,
    },
    RenameSource {
        source: crate::SourceId,
        name: String,
    },
    RemoveSource {
        source: crate::SourceId,
    },
    MoveSource {
        source: crate::SourceId,
        parent: Option<PageId>,
        place: Place<crate::SourceId>,
    },
    AddRepositories {
        area: AreaId,
        parent: Option<PageId>,
        repositories: Vec<crate::Repository>,
    },
    ChangeRepository {
        source: crate::SourceId,
        repository: crate::Repository,
    },
    FollowRepositoryRename {
        source: crate::SourceId,
        repository: crate::Repository,
    },
    AddSourceTab {
        source: crate::SourceId,
        after: Option<crate::SourceTabId>,
        list: crate::SourceList,
        name: String,
        setup: crate::SourceTabSetup,
    },
    UpdateSourceTab {
        source: crate::SourceId,
        tab: crate::SourceTabId,
        name: String,
        setup: crate::SourceTabSetup,
    },
    MoveSourceTab {
        source: crate::SourceId,
        tab: crate::SourceTabId,
        place: Place<crate::SourceTabId>,
    },
    RemoveSourceTab {
        source: crate::SourceId,
        tab: crate::SourceTabId,
    },
    ImportMarkdown {
        area: AreaId,
        parent: Option<PageId>,
        files: Vec<crate::MarkdownFile>,
        images: Vec<crate::MarkdownImage>,
    },
    AddSection {
        page: PageId,
        after: Option<ViewId>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    EditSection {
        page: PageId,
        block: BlockId,
        edits: Vec<crate::SectionEdit>,
    },
    BreakSection {
        page: PageId,
        view: ViewId,
        at: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    JoinSection {
        page: PageId,
        view: ViewId,
    },
    EditText {
        page: PageId,
        block: BlockId,
        at: usize,
        delete: usize,
        insert: String,
    },
    RemoveView {
        page: PageId,
        view: ViewId,
    },
    RemoveViews {
        page: PageId,
        first: ViewId,
        last: ViewId,
    },
    SetTile {
        page: PageId,
        view: ViewId,
        tile: Option<crate::Tile>,
    },
    MoveViews {
        page: PageId,
        first: ViewId,
        last: ViewId,
        after: Option<ViewId>,
    },
    AddTab {
        page: PageId,
        view: ViewId,
        after: Option<TabId>,
        setup: Box<TabSetup>,
    },
    RenameTab {
        page: PageId,
        view: ViewId,
        tab: TabId,
        name: String,
    },
    SetTabLayout {
        page: PageId,
        view: ViewId,
        tab: TabId,
        layout: Layout,
    },
    SetTab {
        page: PageId,
        view: ViewId,
        tab: TabId,
        change: Box<crate::TabChange>,
    },
    SetTabGroup {
        page: PageId,
        view: ViewId,
        tab: TabId,
        group: Option<FieldId>,
    },
    SetTabGroupUnit {
        page: PageId,
        view: ViewId,
        tab: TabId,
        unit: crate::GroupUnit,
    },
    SetTabWeek {
        page: PageId,
        view: ViewId,
        tab: TabId,
        week: bool,
    },
    SetTabCards {
        page: PageId,
        view: ViewId,
        tab: TabId,
        cards: Option<Vec<FieldId>>,
    },
    SetTabDate {
        page: PageId,
        view: ViewId,
        tab: TabId,
        date: Option<FieldId>,
    },
    #[serde(alias = "SetViewSort")]
    SetTabSort {
        page: PageId,
        view: ViewId,
        #[serde(default)]
        tab: TabId,
        #[serde(default)]
        sorts: Vec<crate::Sort>,
    },
    #[serde(alias = "SetViewFilter")]
    SetTabFilter {
        page: PageId,
        view: ViewId,
        #[serde(default)]
        tab: TabId,
        #[serde(default)]
        filters: Vec<crate::Filter>,
    },
    SetTabTotal {
        page: PageId,
        view: ViewId,
        tab: TabId,
        field: FieldId,
        total: Option<crate::Total>,
    },
    SetTabFolded {
        page: PageId,
        view: ViewId,
        tab: TabId,
        folded: Vec<Cell>,
    },
    SetTabSubGroup {
        page: PageId,
        view: ViewId,
        tab: TabId,
        group: Option<FieldId>,
    },
    SetTabSubFolded {
        page: PageId,
        view: ViewId,
        tab: TabId,
        folded: Vec<Cell>,
    },
    SetTabLimit {
        page: PageId,
        view: ViewId,
        tab: TabId,
        field: FieldId,
        value: Cell,
        rows: Option<u32>,
    },
    SetTabEmptyGroups {
        page: PageId,
        view: ViewId,
        tab: TabId,
        field: FieldId,
        shown: bool,
    },
    SetTabHidden {
        page: PageId,
        view: ViewId,
        tab: TabId,
        field: FieldId,
        value: Cell,
        hidden: bool,
    },
    MoveTab {
        page: PageId,
        view: ViewId,
        tab: TabId,
        after: Option<TabId>,
    },
    RemoveTab {
        page: PageId,
        view: ViewId,
        tab: TabId,
    },
    TurnIntoCode {
        page: PageId,
        view: ViewId,
        at: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    TurnIntoText {
        page: PageId,
        block: BlockId,
    },
    TurnIntoMath {
        page: PageId,
        view: ViewId,
        at: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    DuplicatePage {
        page: PageId,
        template: bool,
        #[serde(default)]
        with: crate::Copied,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<PageId>,
    },
    DeletePage {
        page: PageId,
    },
    MovePage {
        page: PageId,
        parent: Option<PageId>,
        place: Place<PageId>,
    },
    CreatePageFrom {
        area: AreaId,
        parent: Option<PageId>,
        template: PageId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<PageId>,
    },
    InsertTemplate {
        page: PageId,
        after: Option<ViewId>,
        template: PageId,
    },
    CopyBlock {
        page: PageId,
        after: Option<ViewId>,
        source: PageId,
        view: ViewId,
    },
    PasteMarkdown {
        page: PageId,
        view: ViewId,
        at: usize,
        #[serde(default)]
        delete: usize,
        text: String,
    },
    EditPage {
        page: PageId,
        read: ActionId,
        passages: Vec<crate::Passage>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hidden: Vec<String>,
    },
    SetCodeLanguage {
        page: PageId,
        block: BlockId,
        language: String,
    },
    AddMediaBlock {
        page: PageId,
        after: Option<ViewId>,
        name: String,
        media_type: String,
        attachment: AttachmentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    AddWhiteboardBlock {
        page: PageId,
        after: Option<ViewId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    AddCalculationBlock {
        page: PageId,
        after: Option<ViewId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    AddChartBlock {
        page: PageId,
        after: Option<ViewId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    SetChart {
        page: PageId,
        block: BlockId,
        setup: crate::ChartSetup,
    },
    AddConversationBlock {
        page: PageId,
        after: Option<ViewId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        conversation: Option<crate::ConversationThread>,
    },
    SetConversation {
        page: PageId,
        block: BlockId,
        conversation: crate::ConversationThread,
    },
    FollowConversationTitle {
        page: PageId,
        block: BlockId,
        title: String,
    },
    SetConversationHeight {
        page: PageId,
        block: BlockId,
        height: u16,
    },
    AddLine {
        page: PageId,
        block: BlockId,
        after: Option<crate::LineId>,
        line: crate::LineSetup,
    },
    SetLine {
        page: PageId,
        block: BlockId,
        line: crate::LineId,
        setup: crate::LineSetup,
    },
    RemoveLine {
        page: PageId,
        block: BlockId,
        line: crate::LineId,
    },
    #[serde(alias = "SetWhiteboardStyle")]
    SetDrawingStyle {
        page: PageId,
        block: BlockId,
        style: crate::DrawingStyle,
    },
    #[serde(alias = "EditWhiteboard")]
    EditDrawing {
        page: PageId,
        block: BlockId,
        add: Vec<crate::Element>,
        change: Vec<crate::ElementChange>,
        remove: Vec<crate::ElementId>,
    },
    CreateApp {
        page: PageId,
        after: Option<ViewId>,
        name: String,
        entry: String,
        files: BTreeMap<String, String>,
    },
    AddAppView {
        page: PageId,
        after: Option<ViewId>,
        app: BlockId,
        title: String,
    },
    SetAppDraftFile {
        page: PageId,
        block: BlockId,
        path: String,
        text: String,
    },
    SetAppDraftAsset {
        page: PageId,
        block: BlockId,
        path: String,
        asset: crate::AppAsset,
    },
    RemoveAppDraftFile {
        page: PageId,
        block: BlockId,
        path: String,
    },
    SetAppDraftCheck {
        page: PageId,
        block: BlockId,
        summary: String,
    },
    SetAppDraftSummary {
        page: PageId,
        block: BlockId,
        summary: String,
    },
    DiscardAppDraft {
        page: PageId,
        block: BlockId,
    },
    ApplyAppDraft {
        page: PageId,
        block: BlockId,
        number: u32,
        #[serde(default)]
        confirm: bool,
    },
    RestoreAppVersion {
        page: PageId,
        block: BlockId,
        number: u32,
        #[serde(default)]
        confirm: bool,
    },
    BindAppConnection {
        page: PageId,
        block: BlockId,
        alias: String,
        table: BlockId,
    },
    UnbindAppConnection {
        page: PageId,
        block: BlockId,
        alias: String,
    },
    SetAppDraftConnection {
        page: PageId,
        block: BlockId,
        alias: String,
        table: BlockId,
    },
    RemoveAppDraftConnection {
        page: PageId,
        block: BlockId,
        alias: String,
    },
    AddDatabaseBlock {
        page: PageId,
        after: Option<ViewId>,
        name: String,
        #[serde(default)]
        layout: Layout,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    ImportTables {
        file: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<crate::ImportPlace>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        made: Vec<(BlockId, String)>,
        tables: Vec<crate::TableChange>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        starts: bool,
    },
    PasteTable {
        page: PageId,
        after: Option<ViewId>,
        name: String,
        change: crate::TableChange,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    DuplicateTable {
        page: PageId,
        after: Option<ViewId>,
        table: BlockId,
        name: String,
        tabs: Vec<TabSetup>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ViewId>,
    },
    AddTableBlock {
        page: PageId,
        name: String,
        fields: Vec<crate::FieldSetup>,
    },
    CreateTable {
        area: AreaId,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<BlockId>,
    },
    AddTableView {
        page: PageId,
        after: Option<ViewId>,
        table: BlockId,
        title: String,
        #[serde(default)]
        tabs: Vec<TabSetup>,
    },
    RenameView {
        page: PageId,
        view: ViewId,
        title: String,
    },
    SetViewTable {
        page: PageId,
        view: ViewId,
        table: BlockId,
    },
    SetViewTables {
        page: PageId,
        view: ViewId,
        tables: Vec<BlockId>,
    },
    JoinField {
        page: PageId,
        view: ViewId,
        table: BlockId,
        field: FieldId,
        column: Option<FieldId>,
    },
    JoinValue {
        page: PageId,
        view: ViewId,
        table: BlockId,
        option: OptionId,
        value: Option<OptionId>,
    },
    NameColumn {
        page: PageId,
        view: ViewId,
        column: FieldId,
        name: String,
    },
    ShowColumn {
        page: PageId,
        view: ViewId,
        column: FieldId,
        shown: bool,
    },
    OrderValues {
        page: PageId,
        view: ViewId,
        column: FieldId,
        values: Vec<OptionId>,
    },
    AddColumn {
        page: PageId,
        view: ViewId,
        tables: Vec<BlockId>,
        name: String,
        kind: FieldKind,
        #[serde(default)]
        column: Option<FieldId>,
    },
    AddViewRow {
        page: PageId,
        view: ViewId,
        block: BlockId,
        place: Place<crate::ViewRow>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cells: Vec<(FieldId, Cell)>,
    },
    MoveViewRow {
        page: PageId,
        view: ViewId,
        block: BlockId,
        row: RowId,
        place: Place<crate::ViewRow>,
        #[serde(default)]
        group: Option<(FieldId, Cell)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Cell>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub: Option<Box<Regroup>>,
    },
    DeleteTable {
        block: BlockId,
    },
    RenameDatabase {
        block: BlockId,
        name: String,
    },
    SetTableIcon {
        block: BlockId,
        icon: String,
    },
    AddFields {
        block: BlockId,
        fields: Vec<crate::FieldSetup>,
    },
    AddField {
        block: BlockId,
        #[serde(alias = "after", deserialize_with = "stored_place")]
        place: Place<FieldId>,
        name: String,
        kind: FieldKind,
    },
    AddIdField {
        block: BlockId,
        place: Place<FieldId>,
        name: String,
        prefix: String,
        numbers: Option<FieldId>,
    },
    SetPrefix {
        block: BlockId,
        field: FieldId,
        prefix: String,
    },
    RenameField {
        block: BlockId,
        field: FieldId,
        name: String,
    },
    SetFieldFormula {
        block: BlockId,
        field: FieldId,
        formula: String,
    },
    RemoveField {
        block: BlockId,
        field: FieldId,
    },
    SetFieldLink {
        block: BlockId,
        field: FieldId,
        table: Option<BlockId>,
    },
    AddOption {
        block: BlockId,
        field: FieldId,
        name: String,
        color: u8,
    },
    SetOption {
        block: BlockId,
        field: FieldId,
        option: OptionId,
        name: String,
        color: u8,
    },
    RemoveOption {
        block: BlockId,
        field: FieldId,
        option: OptionId,
    },
    SetFieldKind {
        block: BlockId,
        field: FieldId,
        kind: FieldKind,
        #[serde(default)]
        several: bool,
    },
    SetFieldSeveral {
        block: BlockId,
        field: FieldId,
        several: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rest: Option<String>,
    },
    SetFieldAddress {
        block: BlockId,
        field: FieldId,
        address: crate::AddressKind,
    },
    SetFieldFormat {
        block: BlockId,
        field: FieldId,
        format: crate::NumberFormat,
    },
    AddRow {
        block: BlockId,
        #[serde(alias = "after", deserialize_with = "stored_place")]
        place: Place<RowId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cells: Vec<(FieldId, Cell)>,
    },
    AddRows {
        block: BlockId,
        rows: Vec<Vec<(FieldId, Cell)>>,
    },
    RemoveRow {
        block: BlockId,
        row: RowId,
    },
    RemoveRows {
        block: BlockId,
        rows: Vec<RowId>,
    },
    MoveRows {
        from: BlockId,
        rows: Vec<RowId>,
        to: BlockId,
        #[serde(default)]
        fields: Vec<(FieldId, crate::FieldMove)>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        apart: bool,
    },
    MoveRow {
        block: BlockId,
        row: RowId,
        place: Place<RowId>,
        #[serde(default)]
        group: Option<(FieldId, Cell)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Cell>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub: Option<Box<Regroup>>,
    },
    SetCell {
        block: BlockId,
        row: RowId,
        field: FieldId,
        value: Cell,
    },
    SetCells {
        block: BlockId,
        row: RowId,
        cells: Vec<(FieldId, Cell)>,
    },
    ChangeValues {
        block: BlockId,
        row: RowId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cells: Vec<(FieldId, Cell)>,
        values: Vec<ValueChange>,
    },
    ChangeTables {
        tables: Vec<crate::TableChange>,
    },
    SetRows {
        block: BlockId,
        sets: Vec<(Vec<RowId>, Cells)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placed: Option<(Vec<RowId>, Place<RowId>)>,
    },
    SetFirstCell {
        block: BlockId,
        row: RowId,
        field: FieldId,
        kind: FieldKind,
        value: Cell,
    },
    SetOutsideRow {
        block: BlockId,
        row: RowId,
        state: crate::OutsideState,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left_out: Vec<FieldId>,
    },
    CreateAutomation {
        setup: Box<AutomationSetup>,
    },
    SetAutomation {
        automation: AutomationId,
        setup: Box<AutomationSetup>,
    },
    SetAutomationOn {
        automation: AutomationId,
        on: bool,
    },
    RemoveAutomation {
        automation: AutomationId,
    },
    EditTemplate {
        template: PageId,
        area: AreaId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<PageId>,
    },
    SetTemplateTables {
        page: PageId,
        with: crate::Copied,
    },
    SetPageTemplate {
        block: BlockId,
        template: Option<PageId>,
    },
    StartPagesAgain {
        block: BlockId,
        rows: Vec<RowId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template: Option<PageId>,
    },
    SetTemplateRemoved {
        template: PageId,
        removed: bool,
    },
    LeaveAutomationsOff {
        page: PageId,
    },
    SetAutomationRole {
        automation: AutomationId,
        role: crate::RoleId,
    },
    CreateRole {
        setup: crate::RoleSetup,
    },
    SetRole {
        role: crate::RoleId,
        setup: crate::RoleSetup,
    },
    RemoveRole {
        role: crate::RoleId,
    },
    SetAgentRole {
        agent: AgentProfileId,
        role: crate::RoleId,
    },
    ProtectTable {
        table: BlockId,
        roles: Vec<crate::RoleId>,
    },
    UnprotectTable {
        table: BlockId,
    },
    ProtectPage {
        page: PageId,
        roles: Vec<crate::RoleId>,
    },
    UnprotectPage {
        page: PageId,
    },
    AddComment {
        page: PageId,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<CommentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<CommentId>,
    },
    EditComment {
        page: PageId,
        comment: CommentId,
        text: String,
    },
    ResolveComment {
        page: PageId,
        comment: CommentId,
        resolved: bool,
    },
    DeleteComment {
        page: PageId,
        comment: CommentId,
    },
    ProtectSource {
        source: crate::SourceId,
        roles: Vec<crate::RoleId>,
    },
    UnprotectSource {
        source: crate::SourceId,
    },
    RequestAgentGrant {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        thread: String,
        profile: AgentProfileId,
    },
    AllowAgentGrant {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        thread: String,
        profile: AgentProfileId,
        role: crate::RoleId,
        area: Option<AreaId>,
        expires: Option<i64>,
    },
    DenyAgentGrant {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        thread: String,
    },
    RevokeAgentGrant {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        thread: String,
    },
    UnlinkAgentGrants {
        link: String,
    },
    CreateCapabilities {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<AreaId>,
    },
    NewInstruction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<PageId>,
    },
    NewSkill {
        name: String,
        description: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_name: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<PageId>,
    },
    AddSkillFile {
        skill: PageId,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<PageId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<BlockId>,
    },
    NewMcpServer {
        name: String,
        connects: crate::McpConnects,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<BlockId>,
    },
    RenameCapability {
        item: crate::CapabilityRef,
        name: String,
    },
    DeleteCapability {
        item: crate::CapabilityRef,
    },
    SetCodeText {
        code: BlockId,
        text: String,
    },
    SetSkillDescription {
        skill: PageId,
        description: String,
    },
    SetSkillByName {
        skill: PageId,
        by_name: bool,
    },
    CreateSet {
        name: String,
        id: crate::SetId,
    },
    RenameSet {
        set: crate::SetId,
        name: String,
    },
    DeleteSet {
        set: crate::SetId,
    },
    SwitchSetEntry {
        set: crate::SetId,
        entry: crate::CapabilityRef,
        on: bool,
    },
    SetTools {
        set: crate::SetId,
        server: crate::BlockId,
        tools: crate::ToolChoice,
    },
    SetDefaultSet {
        set: Option<crate::SetId>,
    },
    NewCli {
        name: String,
        command: String,
        description: String,
        id: crate::CliId,
    },
    EditCli {
        cli: crate::CliId,
        name: String,
        command: String,
        description: String,
    },
    DeleteCli {
        cli: crate::CliId,
    },
    NewFolder {
        kind: crate::FolderKind,
        name: String,
    },
    RenameFolder {
        folder: crate::FolderId,
        name: String,
    },
    DeleteFolder {
        folder: crate::FolderId,
    },
    MoveToFolder {
        item: crate::FolderItem,
        folder: Option<crate::FolderId>,
    },
    SkipVersion {
        server: BlockId,
        version: String,
    },
    StartCapabilities,
    TakeOver {
        host: String,
        instructions: BTreeMap<String, Option<String>>,
        skills: BTreeMap<String, Option<BTreeMap<String, String>>>,
        mcp_servers: BTreeMap<String, Option<String>>,
        #[serde(default)]
        sets: crate::TakenSets,
    },
}

fn unread(files: BTreeMap<String, String>) -> BTreeMap<String, String> {
    files
        .into_keys()
        .map(|path| (path, String::new()))
        .collect()
}

fn unread_items(items: BTreeMap<String, Option<String>>) -> BTreeMap<String, Option<String>> {
    items
        .into_iter()
        .map(|(name, text)| (name, text.map(|_| String::new())))
        .collect()
}

impl Mutation {
    pub(crate) fn page(&self) -> Option<&PageId> {
        match self {
            Self::RenamePage { page, .. }
            | Self::SetPageIcon { page, .. }
            | Self::AddSection { page, .. }
            | Self::EditSection { page, .. }
            | Self::BreakSection { page, .. }
            | Self::JoinSection { page, .. }
            | Self::EditText { page, .. }
            | Self::RemoveView { page, .. }
            | Self::RemoveViews { page, .. }
            | Self::SetTile { page, .. }
            | Self::MoveViews { page, .. }
            | Self::AddTab { page, .. }
            | Self::RenameTab { page, .. }
            | Self::SetTabLayout { page, .. }
            | Self::SetTab { page, .. }
            | Self::SetTabGroup { page, .. }
            | Self::SetTabGroupUnit { page, .. }
            | Self::SetTabWeek { page, .. }
            | Self::SetTabCards { page, .. }
            | Self::SetTabDate { page, .. }
            | Self::SetTabSort { page, .. }
            | Self::SetTabFilter { page, .. }
            | Self::SetTabTotal { page, .. }
            | Self::SetTabFolded { page, .. }
            | Self::SetTabSubGroup { page, .. }
            | Self::SetTabSubFolded { page, .. }
            | Self::SetTabLimit { page, .. }
            | Self::SetTabEmptyGroups { page, .. }
            | Self::SetTabHidden { page, .. }
            | Self::MoveTab { page, .. }
            | Self::RemoveTab { page, .. }
            | Self::TurnIntoCode { page, .. }
            | Self::TurnIntoText { page, .. }
            | Self::TurnIntoMath { page, .. }
            | Self::DuplicatePage { page, .. }
            | Self::DeletePage { page, .. }
            | Self::LeaveAutomationsOff { page }
            | Self::SetTemplateTables { page, .. }
            | Self::MovePage { page, .. }
            | Self::InsertTemplate { page, .. }
            | Self::CopyBlock { page, .. }
            | Self::PasteMarkdown { page, .. }
            | Self::EditPage { page, .. }
            | Self::SetCodeLanguage { page, .. }
            | Self::AddMediaBlock { page, .. }
            | Self::AddWhiteboardBlock { page, .. }
            | Self::AddCalculationBlock { page, .. }
            | Self::AddChartBlock { page, .. }
            | Self::SetChart { page, .. }
            | Self::AddConversationBlock { page, .. }
            | Self::SetConversation { page, .. }
            | Self::FollowConversationTitle { page, .. }
            | Self::SetConversationHeight { page, .. }
            | Self::AddLine { page, .. }
            | Self::SetLine { page, .. }
            | Self::RemoveLine { page, .. }
            | Self::SetDrawingStyle { page, .. }
            | Self::EditDrawing { page, .. }
            | Self::AddDatabaseBlock { page, .. }
            | Self::AddTableBlock { page, .. }
            | Self::DuplicateTable { page, .. }
            | Self::PasteTable { page, .. }
            | Self::ImportTables {
                place: Some(crate::ImportPlace::Page { page, .. }),
                ..
            }
            | Self::AddTableView { page, .. }
            | Self::RenameView { page, .. }
            | Self::SetViewTable { page, .. }
            | Self::SetViewTables { page, .. }
            | Self::JoinField { page, .. }
            | Self::JoinValue { page, .. }
            | Self::NameColumn { page, .. }
            | Self::ShowColumn { page, .. }
            | Self::OrderValues { page, .. }
            | Self::AddColumn { page, .. }
            | Self::AddViewRow { page, .. }
            | Self::MoveViewRow { page, .. }
            | Self::CreateApp { page, .. }
            | Self::AddAppView { page, .. }
            | Self::SetAppDraftFile { page, .. }
            | Self::SetAppDraftAsset { page, .. }
            | Self::RemoveAppDraftFile { page, .. }
            | Self::SetAppDraftConnection { page, .. }
            | Self::RemoveAppDraftConnection { page, .. }
            | Self::SetAppDraftCheck { page, .. }
            | Self::SetAppDraftSummary { page, .. }
            | Self::DiscardAppDraft { page, .. }
            | Self::ApplyAppDraft { page, .. }
            | Self::RestoreAppVersion { page, .. }
            | Self::BindAppConnection { page, .. }
            | Self::UnbindAppConnection { page, .. }
            | Self::ProtectPage { page, .. }
            | Self::UnprotectPage { page }
            | Self::AddComment { page, .. }
            | Self::EditComment { page, .. }
            | Self::ResolveComment { page, .. }
            | Self::DeleteComment { page, .. } => Some(page),
            _ => None,
        }
    }

    pub(crate) fn regrouped(&self) -> Vec<(&FieldId, Option<&Cell>, &Cell)> {
        match self {
            Self::MoveRow {
                group, from, sub, ..
            }
            | Self::MoveViewRow {
                group, from, sub, ..
            } => {
                let group = group.iter().map(|(field, to)| (field, from.as_ref(), to));
                let sub = sub
                    .iter()
                    .map(|sub| (&sub.field, sub.from.as_ref(), &sub.value));
                group.chain(sub).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn also_writes(&self) -> Vec<&BlockId> {
        match self {
            Self::AddColumn { tables, .. } => tables.iter().collect(),
            Self::AddViewRow { block, .. } | Self::MoveViewRow { block, .. } => vec![block],
            Self::ChangeTables { tables } => tables.iter().map(|it| &it.table).collect(),
            Self::ImportTables { made, tables, .. } => {
                let made = |it: &&BlockId| made.iter().any(|(table, _)| table == *it);
                let tables = tables.iter().map(|it| &it.table);
                tables.filter(|it| !made(it)).collect()
            }
            Self::MoveRows { to, .. } => vec![to],
            _ => Vec::new(),
        }
    }

    pub(crate) fn comments(&self) -> bool {
        matches!(
            self,
            Self::AddComment { .. }
                | Self::EditComment { .. }
                | Self::ResolveComment { .. }
                | Self::DeleteComment { .. }
        )
    }

    pub(crate) fn rows(&self) -> Option<(&BlockId, Vec<&RowId>)> {
        match self {
            Self::SetCell { block, row, .. }
            | Self::SetCells { block, row, .. }
            | Self::ChangeValues { block, row, .. }
            | Self::SetFirstCell { block, row, .. }
            | Self::MoveRow { block, row, .. }
            | Self::MoveViewRow { block, row, .. }
            | Self::SetOutsideRow { block, row, .. }
            | Self::RemoveRow { block, row } => Some((block, vec![row])),
            Self::SetRows {
                block,
                sets,
                placed,
            } => {
                let set = sets.iter().flat_map(|(rows, _)| rows);
                let placed = placed.iter().flat_map(|(rows, _)| rows);
                Some((block, set.chain(placed).collect()))
            }
            Self::RemoveRows { block, rows }
            | Self::StartPagesAgain { block, rows, .. }
            | Self::MoveRows {
                from: block, rows, ..
            } => Some((block, rows.iter().collect())),
            _ => None,
        }
    }

    pub(crate) fn recorded(self) -> Self {
        match self {
            Self::ChangeTables { tables } => Self::ChangeTables {
                tables: tables
                    .into_iter()
                    .map(crate::TableChange::recorded)
                    .collect(),
            },
            Self::ImportTables {
                file,
                place,
                made,
                tables,
                starts,
            } => Self::ImportTables {
                file,
                place,
                made,
                tables: tables
                    .into_iter()
                    .map(crate::TableChange::recorded)
                    .collect(),
                starts,
            },
            Self::PasteTable {
                page,
                after,
                name,
                change,
                id,
            } => Self::PasteTable {
                page,
                after,
                name,
                change: change.recorded(),
                id,
            },
            Self::ImportMarkdown {
                area,
                parent,
                files,
                images,
            } => Self::ImportMarkdown {
                area,
                parent,
                files: files
                    .into_iter()
                    .map(|file| crate::MarkdownFile {
                        path: file.path,
                        text: String::new(),
                    })
                    .collect(),
                images,
            },
            Self::PasteMarkdown {
                page,
                view,
                at,
                delete,
                ..
            } => Self::PasteMarkdown {
                page,
                view,
                at,
                delete,
                text: String::new(),
            },
            Self::EditPage { page, read, .. } => Self::EditPage {
                page,
                read,
                passages: Vec::new(),
                hidden: Vec::new(),
            },
            Self::CreateApp {
                page,
                after,
                name,
                entry,
                files,
            } => Self::CreateApp {
                page,
                after,
                name,
                entry,
                files: unread(files),
            },
            Self::SetAppDraftFile {
                page, block, path, ..
            } => Self::SetAppDraftFile {
                page,
                block,
                path,
                text: String::new(),
            },
            Self::AddComment {
                page, answers, id, ..
            } => Self::AddComment {
                page,
                text: String::new(),
                answers,
                id,
            },
            Self::EditComment { page, comment, .. } => Self::EditComment {
                page,
                comment,
                text: String::new(),
            },
            Self::SetCodeText { code, .. } => Self::SetCodeText {
                code,
                text: String::new(),
            },
            Self::TakeOver {
                host,
                instructions,
                skills,
                mcp_servers,
                sets,
            } => Self::TakeOver {
                host,
                instructions: unread_items(instructions),
                skills: skills
                    .into_iter()
                    .map(|(name, files)| (name, files.map(unread)))
                    .collect(),
                mcp_servers: unread_items(mcp_servers),
                sets: sets.named(),
            },
            other => other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub actor: Actor,
    pub origin: Origin,
    pub mutation: Mutation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Created {
    Area(AreaId),
    Page(PageId),
    Block {
        block: BlockId,
        view: ViewId,
    },
    Caret {
        block: BlockId,
        view: ViewId,
        at: usize,
    },
    Table(BlockId),
    Field(FieldId),
    Row(RowId),
    Rows(Vec<RowId>),
    Option(OptionId),
    Tab(TabId),
    Elements(Vec<crate::ElementId>),
    Line(crate::LineId),
    Automation(AutomationId),
    Role(crate::RoleId),
    Source(crate::SourceId),
    Sources(Vec<crate::SourceId>),
    SourceTab(crate::SourceTabId),
    Proposal(crate::ProposalId),
    Code(BlockId),
    Set(crate::SetId),
    Cli(crate::CliId),
    Folder(crate::FolderId),
    Comment(CommentId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changed {
    Workspace,
    Areas,
    Pages(AreaId),
    PageTitle(AreaId, PageId),
    Views(PageId),
    Block(PageId, BlockId),
    Comments(PageId, Option<BlockId>),
    Tables,
    Apps,
    Table(BlockId),
    App(BlockId),
    Automations,
    Templates,
    Starts,
    Asks,
    Roles,
    Proposals,
    Reviews,
    Capabilities,
    Source(crate::SourceId),
    Today,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub action: ActionId,
    pub created: Option<Created>,
    pub changed: Vec<Changed>,
    pub ran: Vec<crate::Ran>,
    pub left: Left,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Left {
    pub cells: usize,
    pub texts: usize,
    pub blocks: usize,
    pub hidden: usize,
    pub purged: usize,
    pub views: usize,
    pub app_views: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub name: &'static str,
    pub value: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unopened {
    Newer { version: i64 },
    Held,
    WrongKey,
}

impl std::fmt::Display for Unopened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Newer { version } => {
                write!(f, "schema version {version} is newer than this Liquid")
            }
            Self::Held => f.write_str("another Liquid session holds this replica"),
            Self::WrongKey => f.write_str("wrong key, or not a Liquid database"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NotAllowed,
    NotFound,
    OutOfRange,
    NoChange,
    NoCheck,
    SectionBoundary,
    WrongKind,
    TooMany,
    TooLong,
    TooLarge,
    Limit(Limit),
    Nested,
    Formula {
        at: usize,
    },
    Denied {
        capability: crate::Capability,
        table: String,
    },
    App(String),
    Changed,
    Conflict,
    Loses,
    Passage(crate::PassageError),
    MovedSince(Box<crate::MovedSince>),
    NoGrant,
    Purged,
    Random,
    Canceled,
    Unopened(Unopened),
    Refused(String),
    Document(String),
    Storage(String),
}

impl From<automerge::AutomergeError> for Error {
    fn from(error: automerge::AutomergeError) -> Self {
        Self::Document(error.to_string())
    }
}
