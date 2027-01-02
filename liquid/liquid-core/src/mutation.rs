use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum FieldKind {
        Text = "text",
        Number = "number",
        Select = "select",
        Date = "date",
        Checkbox = "checkbox",
        File = "file",
        Formula = "formula",
        Button = "button",
        Link = "link",
        Agent = "agent",
        Id = "id",
        CreatedTime = "createdTime",
        CreatedBy = "createdBy",
        EditedTime = "editedTime",
        EditedBy = "editedBy",
    }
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
            Self::Empty | Self::Files(_) | Self::Agent(_) | Self::Id(_) => {}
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

pub(crate) enum At<'a> {
    Workspace,
    Area(&'a AreaId),
    Source(&'a crate::SourceId),
    Page(&'a PageId),
    Comment(&'a PageId),
    App(&'a PageId),
    Table(&'a BlockId),
    Field(&'a BlockId, &'a FieldId),
    Row(&'a BlockId, &'a RowId),
    Unscoped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum TabTarget {
    View { page: PageId, view: ViewId },
    Table { block: BlockId },
}

impl From<(PageId, ViewId)> for TabTarget {
    fn from((page, view): (PageId, ViewId)) -> Self {
        Self::View { page, view }
    }
}

macro_rules! mutations {
    (
        workspace { $($workspace:ident { $($of_workspace:tt)* })* }
        area { $($area:ident { $($of_area:tt)* })* }
        source { $($source:ident { $($of_source:tt)* })* }
        page { $($page:ident { $($of_page:tt)* })* }
        comment { $($comment:ident { $($of_comment:tt)* })* }
        block { $($block:ident { $($of_block:tt)* })* }
        view { $($view:ident { $($of_view:tt)* })* }
        tab { $($tab:ident { $($of_tab:tt)* })* }
        app { $($app:ident { $($of_app:tt)* })* }
        table { $($table:ident { $($of_table:tt)* })* }
        field { $($field:ident { $($of_field:tt)* })* }
        row { $($row:ident { $($of_row:tt)* })* }
        apart { $($apart:ident { $($of_apart:tt)* })* } at { $($change:pat => $at:expr,)* }
        unscoped { $($unscoped:ident $({ $($of_unscoped:tt)* })?)* }
    ) => {
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum Mutation {
            $($workspace { $($of_workspace)* },)*
            $($area { area: AreaId, $($of_area)* },)*
            $($source { source: crate::SourceId, $($of_source)* },)*
            $($page { page: PageId, $($of_page)* },)*
            $($comment { page: PageId, $($of_comment)* },)*
            $($block { page: PageId, block: BlockId, $($of_block)* },)*
            $($view { page: PageId, view: ViewId, $($of_view)* },)*
            $($tab { #[serde(flatten)] target: TabTarget, $($of_tab)* },)*
            $($app { page: PageId, $($of_app)* },)*
            $($table { block: BlockId, $($of_table)* },)*
            $($field { block: BlockId, field: FieldId, $($of_field)* },)*
            $($row { block: BlockId, row: RowId, $($of_row)* },)*
            $($apart { $($of_apart)* },)*
            $($unscoped $({ $($of_unscoped)* })?,)*
        }

        impl Mutation {
            pub(crate) fn at(&self) -> At<'_> {
                match self {
                    $(Self::$workspace { .. } => At::Workspace,)*
                    $(Self::$area { area, .. } => At::Area(area),)*
                    $(Self::$source { source, .. } => At::Source(source),)*
                    $(Self::$page { page, .. } => At::Page(page),)*
                    $(Self::$comment { page, .. } => At::Comment(page),)*
                    $(Self::$block { page, .. } => At::Page(page),)*
                    $(Self::$view { page, .. } => At::Page(page),)*
                    $(Self::$tab { target, .. } => match target {
                        TabTarget::View { page, .. } => At::Page(page),
                        TabTarget::Table { block } => At::Table(block),
                    },)*
                    $(Self::$app { page, .. } => At::App(page),)*
                    $(Self::$table { block, .. } => At::Table(block),)*
                    $(Self::$field { block, field, .. } => At::Field(block, field),)*
                    $(Self::$row { block, row, .. } => At::Row(block, row),)*
                    $($change => $at,)*
                    $(Self::$unscoped { .. } => At::Unscoped,)*
                }
            }
        }
    };
}

mutations! {
    workspace {
        CreateArea {
            name: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<AreaId>,
        }
        RenameWorkspace {
            name: String,
        }
        SetWorkspaceIcon {
            icon: String,
        }
        CreateAutomation {
            setup: Box<AutomationSetup>,
        }
        SetAutomation {
            automation: AutomationId,
            setup: Box<AutomationSetup>,
        }
        SetAutomationOn {
            automation: AutomationId,
            on: bool,
        }
        RemoveAutomation {
            automation: AutomationId,
        }
        SetTemplateRemoved {
            template: PageId,
            removed: bool,
        }
        SetAutomationRole {
            automation: AutomationId,
            role: crate::RoleId,
        }
        CreateRole {
            setup: crate::RoleSetup,
        }
        SetRole {
            role: crate::RoleId,
            setup: crate::RoleSetup,
        }
        RemoveRole {
            role: crate::RoleId,
        }
        SetAgentRole {
            agent: AgentProfileId,
            role: crate::RoleId,
        }
    }
    area {
        RenameArea {
            name: String,
        }
        CreatePage {
            parent: Option<PageId>,
            title: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<PageId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            table: Option<ViewId>,
        }
        AddRepositories {
            parent: Option<PageId>,
            repositories: Vec<crate::SourceRepository>,
        }
        ImportMarkdown {
            parent: Option<PageId>,
            files: Vec<crate::MarkdownFile>,
            #[serde(skip)]
            roots: Vec<usize>,
            images: Vec<crate::MarkdownImage>,
        }
        CreatePageFrom {
            parent: Option<PageId>,
            template: PageId,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            title: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<PageId>,
        }
        CreateTable {
            name: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<BlockId>,
        }
    }
    source {
        RenameSource {
            name: String,
        }
        RemoveSource {}
        MoveSource {
            parent: Option<PageId>,
            place: Place<crate::SourceId>,
        }
        ChangeRepository {
            repository: crate::SourceRepository,
        }
        FollowRepositoryRename {
            from: crate::SourceRepository,
            repository: crate::SourceRepository,
        }
        AddSourceTab {
            after: Option<crate::SourceTabId>,
            list: crate::SourceList,
            name: String,
            setup: crate::SourceTabSetup,
        }
        UpdateSourceTab {
            tab: crate::SourceTabId,
            name: String,
            setup: crate::SourceTabSetup,
        }
        MoveSourceTab {
            tab: crate::SourceTabId,
            place: Place<crate::SourceTabId>,
        }
        RemoveSourceTab {
            tab: crate::SourceTabId,
        }
        ProtectSource {
            roles: Vec<crate::RoleId>,
        }
        UnprotectSource {}
    }
    page {
        RenamePage {
            title: String,
        }
        SetPageSpelling { language: Option<String>, }
        SetPageIcon {
            icon: String,
        }
        AddSection {
            after: Option<ViewId>,
            text: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        TurnBlocks {
            views: Vec<ViewId>,
            turn: crate::BlockTurn,
        }
        RemoveViews {
            first: ViewId,
            last: ViewId,
        }
        MoveViews {
            first: ViewId,
            last: ViewId,
            after: Option<ViewId>,
        }
        DuplicatePage {
            template: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<PageId>,
        }
        DeletePage {}
        MovePage {
            parent: Option<PageId>,
            place: Place<crate::LibraryItem>,
        }
        InsertTemplate {
            after: Option<ViewId>,
            template: PageId,
        }
        CopyBlock {
            after: Option<ViewId>,
            source: PageId,
            view: ViewId,
        }
        EditPage {
            read: ActionId,
            passages: Vec<crate::Passage>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            hidden: Vec<String>,
        }
        AddMediaBlock {
            after: Option<ViewId>,
            name: String,
            media_type: String,
            attachment: AttachmentId,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        AddWhiteboardBlock {
            after: Option<ViewId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        AddCalculationBlock {
            after: Option<ViewId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        AddChartBlock {
            after: Option<ViewId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        AddConversationBlock {
            after: Option<ViewId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            conversation: Option<crate::ConversationThread>,
        }
        AddEmbed {
            after: Option<ViewId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
            embed: crate::Embed,
        }
        AddAppView {
            after: Option<ViewId>,
            app: BlockId,
            title: String,
        }
        AddDatabaseBlock {
            after: Option<ViewId>,
            name: String,
            layout: Layout,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        PasteTable {
            after: Option<ViewId>,
            name: String,
            change: crate::TableChange,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        DuplicateTable {
            after: Option<ViewId>,
            table: BlockId,
            name: String,
            tabs: Vec<TabSetup>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        AddTableBlock {
            name: String,
            fields: Vec<crate::FieldSetup>,
        }
        AddTableView {
            after: Option<ViewId>,
            table: BlockId,
            title: String,
            tabs: Vec<TabSetup>,
        }
        LeaveAutomationsOff {}
        ProtectPage {
            roles: Vec<crate::RoleId>,
        }
        UnprotectPage {}
    }
    comment {
        AddComment {
            text: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            answers: Option<CommentId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<CommentId>,
        }
        EditComment {
            comment: CommentId,
            text: String,
        }
        ResolveComment {
            comment: CommentId,
            resolved: bool,
        }
        DeleteComment {
            comment: CommentId,
        }
    }
    block {
        EditSection {
            edits: Vec<crate::SectionEdit>,
        }
        EditText {
            at: usize,
            delete: usize,
            insert: String,
        }
        TurnIntoText {}
        SetCodeLanguage {
            language: String,
        }
        SetChart {
            setup: crate::ChartSetup,
        }
        SetConversation {
            conversation: crate::ConversationThread,
        }
        FollowConversationTitle {
            title: String,
        }
        SetConversationHeight {
            height: u16,
        }
        SetEmbed {
            embed: crate::Embed,
        }
        AddLine {
            after: Option<crate::LineId>,
            line: crate::LineSetup,
        }
        SetLine {
            line: crate::LineId,
            setup: crate::LineSetup,
        }
        RemoveLine {
            line: crate::LineId,
        }
        SetDrawingStyle {
            style: crate::DrawingStyle,
        }
        EditDrawing {
            add: Vec<crate::Element>,
            change: Vec<crate::ElementChange>,
            remove: Vec<crate::ElementId>,
        }
    }
    view {
        BreakSection {
            at: usize,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        JoinSection {}
        RemoveView {}
        SetTile {
            tile: Option<crate::Tile>,
        }
        TurnIntoCode {
            at: usize,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        TurnIntoMath {
            at: usize,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<ViewId>,
        }
        PasteMarkdown {
            #[serde(default)]
            ours: bool,
            at: usize,
            delete: usize,
            text: String,
        }
        RenameView {
            title: String,
        }
        SetViewTable {
            table: BlockId,
        }
        SetViewTables {
            tables: Vec<BlockId>,
        }
        JoinField {
            table: BlockId,
            field: FieldId,
            column: Option<FieldId>,
        }
        JoinValue {
            table: BlockId,
            option: OptionId,
            value: Option<OptionId>,
        }
        NameColumn {
            column: FieldId,
            name: String,
        }
        ShowColumn {
            column: FieldId,
            shown: bool,
        }
        OrderValues {
            column: FieldId,
            values: Vec<OptionId>,
        }
        AddColumn {
            tables: Vec<BlockId>,
            name: String,
            kind: FieldKind,
            column: Option<FieldId>,
        }
        AddViewRow {
            block: BlockId,
            place: Place<crate::ViewRow>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            cells: Vec<(FieldId, Cell)>,
        }
        MoveViewRow {
            block: BlockId,
            row: RowId,
            place: Place<crate::ViewRow>,
            group: Option<(FieldId, Cell)>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            from: Option<Cell>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            sub: Option<Box<Regroup>>,
        }
    }
    tab {
        AddTab {
            after: Option<TabId>,
            setup: Box<TabSetup>,
        }
        SetTab {
            tab: TabId,
            change: Box<crate::TabChange>,
        }
        MoveTab {
            tab: TabId,
            after: Option<TabId>,
        }
        RemoveTab {
            tab: TabId,
        }
    }
    app {
        CreateApp {
            after: Option<ViewId>,
            name: String,
            entry: String,
            files: BTreeMap<String, String>,
        }
        SetAppDraftFile {
            block: BlockId,
            path: String,
            text: String,
        }
        SetAppDraftAsset {
            block: BlockId,
            path: String,
            asset: crate::AppAsset,
        }
        RemoveAppDraftFile {
            block: BlockId,
            path: String,
        }
        SetAppDraftCheck {
            block: BlockId,
            summary: String,
        }
        SetAppDraftSummary {
            block: BlockId,
            summary: String,
        }
        DiscardAppDraft {
            block: BlockId,
            #[serde(default, skip_serializing_if = "String::is_empty")]
            draft: String,
        }
        ApplyAppDraft {
            block: BlockId,
            #[serde(default, skip_serializing_if = "String::is_empty")]
            draft: String,
            number: u32,
            confirm: bool,
        }
        RestoreAppVersion {
            block: BlockId,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            action: Option<ActionId>,
            number: u32,
            confirm: bool,
        }
        BindAppConnection {
            block: BlockId,
            alias: String,
            table: BlockId,
        }
        UnbindAppConnection {
            block: BlockId,
            alias: String,
        }
        SetAppDraftConnection {
            block: BlockId,
            alias: String,
            table: BlockId,
        }
        RemoveAppDraftConnection {
            block: BlockId,
            alias: String,
        }
    }
    table {
        DeleteTable {}
        MoveTable {
            parent: Option<PageId>,
            place: Place<crate::LibraryItem>,
        }
        RenameDatabase {
            name: String,
        }
        SetTableIcon {
            icon: String,
        }
        AddFields {
            fields: Vec<crate::FieldSetup>,
        }
        AddField {
            place: Place<FieldId>,
            name: String,
            kind: FieldKind,
        }
        AddIdField {
            place: Place<FieldId>,
            name: String,
            prefix: String,
            numbers: Option<FieldId>,
        }
        AddRow {
            place: Place<RowId>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            cells: Vec<(FieldId, Cell)>,
        }
        AddRows {
            rows: Vec<Vec<(FieldId, Cell)>>,
        }
        RemoveRows {
            rows: Vec<RowId>,
        }
        SetRows {
            sets: Vec<(Vec<RowId>, Cells)>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            placed: Option<(Vec<RowId>, Place<RowId>)>,
        }
        SetPageTemplate {
            template: Option<PageId>,
        }
    }
    field {
        SetPrefix {
            prefix: String,
        }
        RenameField {
            name: String,
        }
        SetFieldFormula {
            formula: String,
        }
        RemoveField {}
        SetFieldLink {
            table: Option<BlockId>,
        }
        AddOption {
            name: String,
            color: u8,
        }
        SetOption {
            option: OptionId,
            name: String,
            color: u8,
        }
        RemoveOption {
            option: OptionId,
        }
        SetFieldKind {
            kind: FieldKind,
            several: bool,
        }
        SetFieldSeveral {
            several: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            rest: Option<String>,
        }
        SetFieldAddress {
            address: crate::AddressKind,
        }
        SetFieldFormat {
            format: crate::NumberFormat,
        }
    }
    row {
        RemoveRow {}
        MoveRow {
            place: Place<RowId>,
            group: Option<(FieldId, Cell)>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            from: Option<Cell>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            sub: Option<Box<Regroup>>,
        }
        SetCell {
            field: FieldId,
            value: Cell,
        }
        SetCells {
            cells: Vec<(FieldId, Cell)>,
        }
        ChangeValues {
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            cells: Vec<(FieldId, Cell)>,
            values: Vec<ValueChange>,
        }
        SetFirstCell {
            field: FieldId,
            kind: FieldKind,
            value: Cell,
        }
        SetOutsideRow {
            state: crate::OutsideState,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            left_out: Vec<FieldId>,
        }
    }
    apart {
        ImportTables {
            file: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            place: Option<crate::ImportPlace>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            made: Vec<(BlockId, String)>,
            tables: Vec<crate::TableChange>,
        }
        MoveRows {
            from: BlockId,
            rows: Vec<RowId>,
            to: BlockId,
            fields: Vec<(FieldId, crate::FieldMove)>,
            #[serde(default, skip_serializing_if = "std::ops::Not::not")]
            apart: bool,
        }
        ChangeTables {
            tables: Vec<crate::TableChange>,
        }
        EditTemplate {
            template: PageId,
            area: AreaId,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<PageId>,
        }
        ProtectTable {
            table: BlockId,
            roles: Vec<crate::RoleId>,
        }
        UnprotectTable {
            table: BlockId,
        }
    } at {
        Mutation::EditTemplate { area, .. } => At::Area(area),
        Mutation::ProtectTable { table, .. } | Mutation::UnprotectTable { table } => At::Table(table),
        Mutation::MoveRows { from, .. } => At::Table(from),
        Mutation::ImportTables { place: Some(crate::ImportPlace::Area { area, .. }), .. } => {
            At::Area(area)
        },
        Mutation::ImportTables { place: Some(crate::ImportPlace::Page { page, .. }), .. } => {
            At::Page(page)
        },
        Mutation::ImportTables { place: None, tables, .. } | Mutation::ChangeTables { tables } => {
            tables.first().map_or(At::Unscoped, |change| At::Table(&change.table))
        },
    }
    unscoped {
        AddSource {
            area: AreaId,
            parent: Option<PageId>,
            name: String,
            kind: crate::SourceKind,
        }
        RequestAgentGrant {
            host: String,
            thread: String,
            profile: AgentProfileId,
        }
        AllowAgentGrant {
            host: String,
            thread: String,
            profile: AgentProfileId,
            role: crate::RoleId,
            area: Option<AreaId>,
            expires: Option<i64>,
        }
        DenyAgentGrant {
            host: String,
            thread: String,
        }
        RevokeAgentGrant {
            host: String,
            thread: String,
        }
        UnlinkAgentGrants {
            link: String,
        }
        CreateCapabilities {
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<AreaId>,
        }
        NewInstruction {
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<PageId>,
        }
        NewSkill {
            name: String,
            description: String,
            #[serde(default, skip_serializing_if = "std::ops::Not::not")]
            by_name: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<PageId>,
        }
        AddSkillFile {
            skill: PageId,
            path: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            page: Option<PageId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            code: Option<BlockId>,
        }
        NewMcpServer {
            name: String,
            connects: crate::McpConnects,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            id: Option<BlockId>,
        }
        RenameCapability {
            item: crate::CapabilityRef,
            name: String,
        }
        DeleteCapability {
            item: crate::CapabilityRef,
        }
        SetCodeText {
            code: BlockId,
            text: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            based_on: Option<String>,
        }
        SetSkillDescription {
            skill: PageId,
            description: String,
        }
        SetSkillByName {
            skill: PageId,
            by_name: bool,
        }
        CreateSet {
            name: String,
            id: crate::SetId,
        }
        RenameSet {
            set: crate::SetId,
            name: String,
        }
        DeleteSet {
            set: crate::SetId,
        }
        SwitchSetEntry {
            set: crate::SetId,
            entry: crate::CapabilityRef,
            on: bool,
        }
        SetDefaultSet {
            set: Option<crate::SetId>,
        }
        NewCli {
            name: String,
            command: String,
            description: String,
            id: crate::CliId,
        }
        EditCli {
            cli: crate::CliId,
            name: String,
            command: String,
            description: String,
        }
        DeleteCli {
            cli: crate::CliId,
        }
        NewFolder {
            kind: crate::FolderKind,
            name: String,
        }
        RenameFolder {
            folder: crate::FolderId,
            name: String,
        }
        DeleteFolder {
            folder: crate::FolderId,
        }
        MoveToFolder {
            item: crate::FolderItem,
            folder: Option<crate::FolderId>,
        }
        SkipVersion {
            server: BlockId,
            version: String,
        }
        StartCapabilities
        TakeOver {
            host: String,
            instructions: BTreeMap<String, Option<String>>,
            skills: BTreeMap<String, Option<BTreeMap<String, String>>>,
            mcp_servers: BTreeMap<String, Option<String>>,
            sets: crate::TakenSets,
        }
    }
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
        match self.at() {
            At::Page(page) | At::Comment(page) | At::App(page) => Some(page),
            _ => None,
        }
    }

    pub(crate) fn edited_cells<'a>(
        &'a self,
        mut visit: impl FnMut(&'a BlockId, &'a RowId, &'a FieldId, Option<&'a Cell>),
    ) {
        match self {
            Self::SetCell {
                block, row, field, ..
            } => visit(block, row, field, None),
            Self::SetCells { block, row, cells }
            | Self::ChangeValues {
                block, row, cells, ..
            } => {
                for (field, _) in cells {
                    visit(block, row, field, None);
                }
                if let Self::ChangeValues { values, .. } = self {
                    for change in values {
                        visit(block, row, &change.field, Some(&change.remove));
                    }
                }
            }
            Self::SetRows { block, sets, .. } => {
                for (rows, cells) in sets {
                    for row in rows {
                        for (field, _) in cells {
                            visit(block, row, field, None);
                        }
                    }
                }
            }
            Self::MoveRow { block, row, .. } | Self::MoveViewRow { block, row, .. } => {
                for (field, from, _) in self.regrouped() {
                    visit(block, row, field, from);
                }
            }
            _ => {}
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

    pub(crate) fn rows(&self) -> Option<(&BlockId, Vec<&RowId>)> {
        match self {
            Self::MoveViewRow { block, row, .. } => Some((block, vec![row])),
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
            | Self::MoveRows {
                from: block, rows, ..
            } => Some((block, rows.iter().collect())),
            _ => match self.at() {
                At::Row(block, row) => Some((block, vec![row])),
                _ => None,
            },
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
            } => Self::ImportTables {
                file,
                place,
                made,
                tables: tables
                    .into_iter()
                    .map(crate::TableChange::recorded)
                    .collect(),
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
                ..
            } => Self::ImportMarkdown {
                roots: Vec::new(),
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
                ours: false,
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
                based_on: None,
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
    LinkedFrom(PageId),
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
    pub went: Vec<crate::Went>,
    pub stays: Vec<crate::Stays>,
}

impl Applied {
    pub(crate) fn new(action: ActionId, changed: Vec<Changed>) -> Self {
        Self {
            action,
            created: None,
            changed,
            ran: Vec::new(),
            left: Left::default(),
            went: Vec::new(),
            stays: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Left {
    pub notices: Vec<String>,
    pub cells: usize,
    pub texts: usize,
    pub blocks: usize,
    pub hidden: usize,
    pub purged: usize,
    pub views: usize,
    pub app_views: usize,
    pub unnamed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub name: &'static str,
    pub value: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unopened {
    Newer { version: i64 },
    Older,
    Held,
    WrongKey,
    Damaged,
}

impl std::fmt::Display for Unopened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Newer { version } => {
                write!(f, "schema version {version} is newer than this Liquid")
            }
            Self::Older => f.write_str(
                "This Workspace comes from an older version of Liquid, and this version cannot open \
                 it. You can make a new Workspace.",
            ),
            Self::Held => f.write_str("another Liquid session holds this replica"),
            Self::Damaged => f.write_str("the Workspace file is damaged"),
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
    DraftChanged,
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
