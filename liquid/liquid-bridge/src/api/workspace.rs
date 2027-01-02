use flutter_rust_bridge::frb;
use liquid_core::{
    AddressKind, AppAction, AppConnection, AppEntry, BlockTurn, Conversation, ConversationThread,
    DrawingStyle, Embed, FieldKind, LineSetup, LostValue, Tile,
};

use super::automation::{BridgeAutomationSetup, BridgeRan, BridgeWorkspaceAutomation};
use super::calculation::BridgeLine;
use super::chart::{BridgeChart, BridgeChartMoves, BridgeChartSetup};
use super::comment::{BridgeComments, BridgeLinkSource};
use super::database::{
    BridgeCell, BridgeComputed, BridgeDatabase, BridgeFieldCell, BridgeFieldTotal, BridgeFilter,
    BridgeGroup, BridgeGroupUnit, BridgeLayout, BridgeNumberFormat, BridgeRegroup, BridgeRow,
    BridgeSort, BridgeSubGroup, BridgeSubGrouping, BridgeTab,
};
use super::diff_lines::BridgeFileLines;
use super::drawing::{BridgeDrawing, BridgeDrawingEdit};
use super::history::BridgeActor;
use super::joined::{BridgeConversion, BridgeJoinedTables};
use super::media::BridgeMedia;
use super::moving::BridgeFieldMove;
use super::role::{
    BridgeAgentRole, BridgeRole, BridgeRoleAllows, BridgeRoleSetup, BridgeSensitive,
};
use super::section::{BridgeParagraph, BridgeSectionEdit};

pub const MAX_WINDOW: i64 = 500;

#[frb(sync)]
pub fn block_changed(error: String) -> bool {
    error == crate::state::BLOCK_CHANGED
}

#[frb(sync)]
#[must_use]
pub fn can_embed(embed: Embed) -> bool {
    embed.checked().is_ok()
}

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
    SetTab,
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
    AddEmbed,
    SetEmbed,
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
    SetTemplateRemoved,
    LeaveAutomationsOff,
    DeletePage,
    MovePage,
    MoveTable,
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
    SetPageSpelling,
    TurnBlocks,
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
    pub named: Option<Vec<String>>,
    pub kind: BridgeMutationKind,
    pub area: Option<String>,
    pub page: Option<String>,
    pub parent: Option<String>,
    pub block: Option<String>,
    pub view: Option<String>,
    pub id: Option<String>,
    pub after: Option<String>,
    pub replace: Option<String>,
    pub last: bool,
    pub text: Option<String>,
    pub at: i64,
    pub delete: i64,
    pub edits: Vec<BridgeSectionEdit>,
    pub field: Option<String>,
    pub row: Option<String>,
    pub field_kind: Option<FieldKind>,
    pub format: Option<BridgeNumberFormat>,
    pub address: Option<AddressKind>,
    pub link: Option<String>,
    pub color: i64,
    pub option: Option<String>,
    pub cell: Option<BridgeCell>,
    pub from: Option<BridgeCell>,
    pub tab: Option<String>,
    pub tile: Option<Tile>,
    pub last_view: Option<String>,
    pub layout: BridgeLayout,
    pub tabs: Vec<BridgeTab>,
    pub media_type: Option<String>,
    pub attachment: Option<String>,
    pub drawing_style: Option<DrawingStyle>,
    pub drawing: Option<BridgeDrawingEdit>,
    pub line: Option<String>,
    pub line_setup: Option<LineSetup>,
    pub chart: Option<BridgeChartSetup>,
    pub conversation: Option<ConversationThread>,
    pub embed: Option<Embed>,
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
    pub comment: Option<String>,
    #[frb(default = "const []")]
    pub rows: Vec<String>,
    #[frb(default = "const []")]
    pub moves: Vec<BridgeFieldMove>,
    #[frb(default = "const []")]
    pub views: Vec<String>,
    pub turn: Option<BlockTurn>,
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
    pub revision: i64,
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
    Embed,
    Database,
    JoinedTables,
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
    Library,
    TablesTaken,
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
    Outline,
    LinkedFrom,
    PageText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDependentKind {
    Table,
    Link,
    Formula,
    Chart,
    Calculation,
    View,
    OwnAutomation,
    WorkspaceAutomation,
    Unreadable,
    App,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDeletion {
    pub pages: Vec<String>,
    pub tables: Vec<BridgeTableLoss>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTableLoss {
    pub id: String,
    pub name: String,
    pub rows: i64,
    pub written: i64,
    pub shown: Vec<String>,
    pub dependents: Vec<BridgeDependent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDependent {
    pub table: Option<String>,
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
    pub spelling: Option<String>,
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
    pub kind: Option<FieldKind>,
    #[frb(default = false)]
    pub links: bool,
    #[frb(default = false)]
    pub formula: bool,
    pub rows: i64,
    pub shown: Vec<LostValue>,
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
pub struct BridgePlacement {
    pub id: String,
    pub parent: Option<String>,
    pub row: Option<BridgeRowPage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTable {
    pub app: Option<String>,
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
    Embed,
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
    pub tile: Option<Tile>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppFile {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppDraft {
    pub content: String,
    pub files: Vec<BridgeAppFile>,
    pub check: Option<String>,
    pub author: Option<BridgeActor>,
    pub host: Option<String>,
    pub thread: Option<String>,
    pub changes: Vec<BridgeFileLines>,
    pub connections: Vec<BridgeDraftConnection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDraftConnection {
    pub alias: String,
    pub table: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAppDrops {
    pub lost: Vec<String>,
    pub mark: String,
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
pub struct BridgeApp {
    pub actions: Vec<AppAction>,
    pub connections: Vec<AppConnection>,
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
    pub dates: Vec<i64>,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHeading {
    pub view: String,
    pub index: i64,
    pub paragraph: String,
    pub line: i64,
    pub level: i64,
    pub text: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgePageText {
    pub view: String,
    pub block: String,
    pub kind: BridgeBlockKind,
    pub text: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeAnswer {
    pub deletion: Option<BridgeDeletion>,
    #[frb(default = "const []")]
    pub library: Vec<BridgePlacement>,
    pub revision: i64,
    pub formulas: Vec<BridgeComputed>,
    pub areas: Vec<BridgeArea>,
    pub pages: Vec<BridgePage>,
    pub views: Vec<BridgeView>,
    #[frb(default = "const []")]
    pub page_text: Vec<BridgePageText>,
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
    pub outline: Vec<BridgeHeading>,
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
    pub conversation: Option<Conversation>,
    pub embed: Option<Embed>,
    pub entered_here: bool,
    pub follows: Vec<BridgeResource>,
    #[frb(default = "const []")]
    pub drawn_from: Vec<BridgeChange>,
    pub moves: Option<BridgeChartMoves>,
    pub automations: Vec<BridgeWorkspaceAutomation>,
    pub roles: Vec<BridgeRole>,
    pub allows: Vec<BridgeRoleAllows>,
    pub dependents: Vec<BridgeDependent>,
    pub apps: Vec<AppEntry>,
    pub app: Option<BridgeApp>,
    pub proposals: Vec<BridgeProposal>,
    pub agent_roles: Vec<BridgeAgentRole>,
    pub agent_grants: Vec<BridgeAgentGrant>,
    pub id_offer: Option<BridgeIdOffer>,
    pub comments: Option<BridgeComments>,
    #[frb(default = "const []")]
    pub linked_from: Vec<BridgeLinkSource>,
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
    LinkedFrom,
    Source,
    Outline,
    Minute,
    History,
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
