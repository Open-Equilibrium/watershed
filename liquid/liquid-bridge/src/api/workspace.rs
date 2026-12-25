use flutter_rust_bridge::frb;

use super::automation::{BridgeAutomationSetup, BridgeRan, BridgeWorkspaceAutomation};
use super::calculation::{BridgeLine, BridgeLineSetup};
use super::chart::{BridgeChart, BridgeChartMoves, BridgeChartSetup};
use super::comment::BridgeComments;
use super::conversation::{BridgeConversation, BridgeConversationThread};
use super::database::{
    BridgeAddressKind, BridgeCell, BridgeComputed, BridgeDatabase, BridgeFieldCell,
    BridgeFieldKind, BridgeFieldTotal, BridgeFilter, BridgeGroup, BridgeGroupUnit, BridgeLayout,
    BridgeNumberFormat, BridgeRegroup, BridgeRow, BridgeSort, BridgeSubGroup, BridgeSubGrouping,
    BridgeTab, BridgeTotal,
};
use super::drawing::{BridgeDrawing, BridgeDrawingEdit, BridgeDrawingStyle};
use super::history::BridgeActor;
use super::joined::{BridgeConversion, BridgeJoinedTables};
use super::media::BridgeMedia;
use super::moving::BridgeFieldMove;
use super::role::{
    BridgeAgentRole, BridgeRole, BridgeRoleAllows, BridgeRoleSetup, BridgeSensitive,
};
use super::section::{BridgeParagraph, BridgeSectionEdit};
use super::templates::BridgeCopied;

pub const MAX_WINDOW: i64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMutationKind {
    RenameWorkspace,
    SetWorkspaceIcon,
    CreateArea,
    RenameArea,
    CreatePage,
    RenamePage,
    SetPageIcon,
    AddSection,
    EditSection,
    BreakSection,
    JoinSection,
    EditText,
    RemoveView,
    RemoveViews,
    SetTile,
    MoveViews,
    AddTab,
    RenameTab,
    SetTabLayout,
    SetTabGroup,
    SetTabGroupUnit,
    SetTabWeek,
    SetTabCards,
    SetTabDate,
    SetTabSort,
    SetTabFilter,
    SetTabTotal,
    SetTabFolded,
    SetTabSubGroup,
    SetTabSubFolded,
    SetTabLimit,
    SetTabEmptyGroups,
    SetTabHidden,
    MoveTab,
    RemoveTab,
    TurnIntoCode,
    TurnIntoText,
    TurnIntoMath,
    SetCodeLanguage,
    AddMediaBlock,
    AddWhiteboardBlock,
    AddCalculationBlock,
    AddChartBlock,
    SetChart,
    AddConversationBlock,
    SetConversation,
    FollowConversationTitle,
    SetConversationHeight,
    AddLine,
    SetLine,
    RemoveLine,
    SetDrawingStyle,
    EditDrawing,
    AddDatabaseBlock,
    CreateTable,
    AddTableView,
    AddAppView,
    DuplicateTable,
    RenameView,
    SetViewTable,
    SetViewTables,
    JoinField,
    JoinValue,
    NameColumn,
    ShowColumn,
    OrderValues,
    AddColumn,
    AddViewRow,
    MoveViewRow,
    DeleteTable,
    RenameDatabase,
    SetTableIcon,
    SetPageTemplate,
    StartPagesAgain,
    AddField,
    AddIdField,
    SetPrefix,
    RenameField,
    SetFieldFormula,
    SetFieldKind,
    SetFieldAddress,
    SetFieldSeveral,
    SetFieldFormat,
    RemoveField,
    SetFieldLink,
    AddOption,
    SetOption,
    RemoveOption,
    AddRow,
    RemoveRow,
    MoveRow,
    MoveRows,
    SetCell,
    ChangeValues,
    LinkRow,
    CreateAutomation,
    SetAutomation,
    SetAutomationOn,
    RemoveAutomation,
    SetAutomationRole,
    CreateRole,
    SetRole,
    RemoveRole,
    ProtectTable,
    UnprotectTable,
    ProtectPage,
    UnprotectPage,
    ProtectSource,
    UnprotectSource,
    SetAgentRole,
    PasteMarkdown,
    DuplicatePage,
    CreatePageFrom,
    InsertTemplate,
    EditTemplate,
    SetTemplateTables,
    SetTemplateRemoved,
    LeaveAutomationsOff,
    DeletePage,
    MovePage,
    CopyBlock,
    BindAppConnection,
    UnbindAppConnection,
    SetAppDraftConnection,
    RemoveAppDraftConnection,
    SetAppDraftFile,
    RemoveAppDraftFile,
    SetAppDraftCheck,
    SetAppDraftSummary,
    DiscardAppDraft,
    ApplyAppDraft,
    RestoreAppVersion,
    SetOutsideRow,
    AddComment,
    EditComment,
    ResolveComment,
    DeleteComment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTextStyle {
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    Bullet,
    Numbered,
    Todo,
    Done,
    Quote,
    Toggle,
    Folded,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeMutation {
    pub kind: BridgeMutationKind,
    pub area: Option<String>,
    pub page: Option<String>,
    pub parent: Option<String>,
    pub block: Option<String>,
    pub view: Option<String>,
    pub id: Option<String>,
    pub after: Option<String>,
    pub last: bool,
    pub text: Option<String>,
    pub at: i64,
    pub delete: i64,
    pub edits: Vec<BridgeSectionEdit>,
    pub field: Option<String>,
    pub row: Option<String>,
    pub field_kind: Option<BridgeFieldKind>,
    pub group_unit: Option<BridgeGroupUnit>,
    pub card_fields: Option<Vec<String>>,
    pub format: Option<BridgeNumberFormat>,
    pub address: Option<BridgeAddressKind>,
    pub link: Option<String>,
    pub color: i64,
    pub option: Option<String>,
    pub cell: Option<BridgeCell>,
    pub from: Option<BridgeCell>,
    pub sorts: Vec<BridgeSort>,
    pub filters: Vec<BridgeFilter>,
    pub tab: Option<String>,
    pub tile: Option<BridgeTile>,
    pub last_view: Option<String>,
    pub layout: BridgeLayout,
    pub tabs: Vec<BridgeTab>,
    pub media_type: Option<String>,
    pub attachment: Option<String>,
    pub drawing_style: Option<BridgeDrawingStyle>,
    pub drawing: Option<BridgeDrawingEdit>,
    pub line: Option<String>,
    pub line_setup: Option<BridgeLineSetup>,
    pub total: Option<BridgeTotal>,
    pub chart: Option<BridgeChartSetup>,
    pub conversation: Option<BridgeConversationThread>,
    pub height: Option<i64>,
    pub automation: Option<String>,
    pub automation_setup: Option<BridgeAutomationSetup>,
    pub on: bool,
    pub path: Option<String>,
    pub version: i64,
    pub confirm: bool,
    pub role: Option<String>,
    pub role_setup: Option<BridgeRoleSetup>,
    pub roles: Vec<String>,
    pub template: Option<String>,
    pub copied: Option<BridgeCopied>,
    pub source: Option<String>,
    pub table: Option<String>,
    pub agent: Option<String>,
    pub tables: Vec<String>,
    pub column: Option<String>,
    pub value: Option<String>,
    pub values: Vec<String>,
    pub after_table: Option<String>,
    pub cells: Vec<BridgeFieldCell>,
    pub prefix: Option<String>,
    pub sub: Option<BridgeRegroup>,
    pub limit: Option<i64>,
    pub comment: Option<String>,
    #[frb(default = "const []")]
    pub rows: Vec<String>,
    #[frb(default = "const []")]
    pub moves: Vec<BridgeFieldMove>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApplied {
    pub action: String,
    pub area: Option<String>,
    pub page: Option<String>,
    pub block: Option<String>,
    pub view: Option<String>,
    pub at: Option<i64>,
    pub field: Option<String>,
    pub row: Option<String>,
    pub rows: Vec<String>,
    pub option: Option<String>,
    pub tab: Option<String>,
    pub elements: Vec<String>,
    pub line: Option<String>,
    pub automation: Option<String>,
    pub role: Option<String>,
    pub comment: Option<String>,
    pub ran: Vec<BridgeRan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeQueryKind {
    Workspace,
    Areas,
    Pages,
    Views,
    Section,
    Code,
    Math,
    Media,
    Drawing,
    Calculation,
    Chart,
    Conversation,
    Database,
    JoinedTables,
    Conversion,
    Surplus,
    Rows,
    Groups,
    Search,
    Tables,
    TableViews,
    Automations,
    Roles,
    Allows,
    Formulas,
    BlockMarkdown,
    TableDependents,
    RowPage,
    App,
    Apps,
    Proposals,
    AgentRoles,
    AgentGrants,
    AppDraft,
    IdAtEnd,
    IdOffer,
    ChartMoves,
    Comments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDependentKind {
    Chart,
    Calculation,
    View,
    OwnAutomation,
    WorkspaceAutomation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDependent {
    pub kind: BridgeDependentKind,
    pub name: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeQuery {
    pub kind: BridgeQueryKind,
    pub area: Option<String>,
    pub page: Option<String>,
    pub block: Option<String>,
    pub start: i64,
    pub limit: i64,
    pub field: Option<String>,
    pub sorts: Vec<BridgeSort>,
    pub filters: Vec<BridgeFilter>,
    #[frb(default = "const []")]
    pub within: Vec<BridgeFilter>,
    pub group_unit: Option<BridgeGroupUnit>,
    pub row: Option<String>,
    pub search: Option<String>,
    pub totals: Vec<BridgeFieldTotal>,
    pub view: Option<String>,
    #[frb(default = "const []")]
    pub tables: Vec<String>,
    pub field_kind: Option<BridgeFieldKind>,
    #[frb(default = false)]
    pub several: bool,
    pub step: Option<String>,
    pub sub: Option<BridgeSubGrouping>,
    pub empty_groups: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeArea {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePage {
    pub id: String,
    pub parent: Option<String>,
    pub title: String,
    pub icon: String,
    pub template: bool,
    pub protected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProposal {
    pub id: String,
    pub actor: BridgeActor,
    pub host: Option<String>,
    pub thread: Option<String>,
    pub sensitive: Option<BridgeSensitive>,
    pub moves: bool,
    pub at: i64,
    pub description: String,
    pub template: Option<String>,
    pub title: Option<String>,
    pub area: Option<String>,
    pub under: Option<String>,
    pub joins: Option<String>,
    pub loss: Option<BridgeLoss>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLoss {
    pub mark: String,
    pub fields: Vec<BridgeFieldLoss>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFieldLoss {
    pub table: String,
    pub name: String,
    pub kind: Option<BridgeFieldKind>,
    #[frb(default = false)]
    pub links: bool,
    #[frb(default = false)]
    pub formula: bool,
    pub rows: i64,
    pub shown: Vec<BridgeLost>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLost {
    pub title: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeGrantState {
    Requested,
    Allowed,
    Denied,
    Revoked,
    Unlinked,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentGrant {
    pub host: String,
    pub host_name: String,
    pub linked: bool,
    pub thread: String,
    pub profile: String,
    pub role: Option<String>,
    pub area: Option<String>,
    pub expires: Option<i64>,
    pub state: BridgeGrantState,
    #[frb(default = "const []")]
    pub offered: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTable {
    pub id: String,
    pub area: String,
    pub name: String,
    pub icon: String,
    pub protected: bool,
    pub template: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeShown {
    pub page: String,
    pub view: String,
    pub title: String,
    pub tabs: Vec<BridgeTab>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBlockKind {
    Section,
    Database,
    Code,
    Media,
    Whiteboard,
    Calculation,
    Chart,
    Math,
    App,
    Conversation,
    Unknown,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeView {
    pub id: String,
    pub block: String,
    pub title: String,
    pub kind: BridgeBlockKind,
    pub kind_name: Option<String>,
    pub tabs: Vec<BridgeTab>,
    pub tile: Option<BridgeTile>,
    #[frb(default = "const []")]
    pub tables: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAppViewKind {
    Tree,
    Refused,
    Crashed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppView {
    pub kind: BridgeAppViewKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppPicture {
    pub bytes: Vec<u8>,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppFonts {
    pub key: String,
    pub fonts: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAppChangeKind {
    Added,
    Changed,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppFile {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppChange {
    pub path: String,
    pub kind: BridgeAppChangeKind,
    pub patch: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppDraft {
    pub files: Vec<BridgeAppFile>,
    pub check: Option<String>,
    pub author: Option<BridgeActor>,
    pub host: Option<String>,
    pub thread: Option<String>,
    pub changes: Vec<BridgeAppChange>,
    pub connections: Vec<BridgeDraftConnection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDraftConnection {
    pub alias: String,
    pub table: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppVersion {
    pub number: i64,
    pub action: String,
    pub at: i64,
    pub author: Option<BridgeActor>,
    pub summary: String,
    pub in_use: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppEntry {
    pub id: String,
    pub page: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppAction {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppConnection {
    pub alias: String,
    pub table: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApp {
    pub actions: Vec<BridgeAppAction>,
    pub connections: Vec<BridgeAppConnection>,
    pub draft: Option<BridgeAppDraft>,
    pub versions: Vec<BridgeAppVersion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFound {
    Page,
    Table,
    Text,
    Source,
    Row,
    Media,
    Comment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHit {
    pub found: BridgeFound,
    pub id: String,
    pub page: Option<String>,
    pub row_page: Option<BridgeRowPage>,
    pub author: Option<BridgeActor>,
    pub text: String,
    pub shown_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIdOffer {
    pub prefix: String,
    pub numbered: bool,
    pub column: Option<String>,
    pub from_column: i64,
    pub new_numbers: i64,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRowPage {
    pub page: String,
    pub area: String,
    pub table: String,
    pub row: String,
    pub title: String,
    pub written: bool,
    pub moved_to: Option<String>,
    #[frb(default = false)]
    pub starts_again: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeTile {
    pub column: u8,
    pub span: u8,
    pub rows: Option<u16>,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeAnswer {
    pub formulas: Vec<BridgeComputed>,
    pub areas: Vec<BridgeArea>,
    pub pages: Vec<BridgePage>,
    pub views: Vec<BridgeView>,
    pub count: i64,
    pub arranged: bool,
    pub text: Option<String>,
    pub section: Vec<BridgeParagraph>,
    pub language: Option<String>,
    pub media: Option<BridgeMedia>,
    pub drawing: Option<BridgeDrawing>,
    pub database: Option<BridgeDatabase>,
    pub joined: Option<BridgeJoinedTables>,
    pub conversion: Option<BridgeConversion>,
    pub incomplete: bool,
    pub rows: Vec<BridgeRow>,
    pub row_page: Option<BridgeRowPage>,
    pub earlier_page: Option<BridgeRowPage>,
    pub groups: Vec<BridgeGroup>,
    #[frb(default = "const []")]
    pub subs: Vec<BridgeSubGroup>,
    pub hits: Vec<BridgeHit>,
    pub tables: Vec<BridgeTable>,
    pub shown: Vec<BridgeShown>,
    pub icon: Option<String>,
    pub unsaved: Option<String>,
    pub lines: Vec<BridgeLine>,
    pub totals: Vec<BridgeComputed>,
    pub chart: Option<BridgeChart>,
    pub conversation: Option<BridgeConversation>,
    pub follows: Vec<BridgeResource>,
    #[frb(default = "const []")]
    pub drawn_from: Vec<BridgeChange>,
    pub moves: Option<BridgeChartMoves>,
    pub automations: Vec<BridgeWorkspaceAutomation>,
    pub roles: Vec<BridgeRole>,
    pub allows: Vec<BridgeRoleAllows>,
    pub dependents: Vec<BridgeDependent>,
    pub apps: Vec<BridgeAppEntry>,
    pub app: Option<BridgeApp>,
    pub proposals: Vec<BridgeProposal>,
    pub agent_roles: Vec<BridgeAgentRole>,
    pub agent_grants: Vec<BridgeAgentGrant>,
    pub id_offer: Option<BridgeIdOffer>,
    pub comments: Option<BridgeComments>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BridgeResourceKind {
    Workspace,
    Areas,
    Pages,
    Views,
    Block,
    Tables,
    Table,
    Apps,
    App,
    Automations,
    Starts,
    Roles,
    Proposals,
    Templates,
    Reviews,
    Capabilities,
    Today,
    Asks,
    LocalModel,
    Comments,
    Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BridgeResource {
    pub kind: BridgeResourceKind,
    pub area: Option<String>,
    pub page: Option<String>,
    pub block: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChange {
    pub resource: BridgeResource,
    pub seq: i64,
}
