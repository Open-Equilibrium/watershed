use liquid_core::{
    Actor, AgentGrant, AgentProfileId, AreaId, AttachmentId, AutomationId, BlockId, BlockKind,
    Changed, Dependent, Error, FieldId, GrantState, LineId, Mutation, OptionId, PageId, Place,
    Proposal, RowId, SourceId, TabId, TextStyle, Tile, ViewId,
};

use super::automation::{BridgeAutomationSetup, BridgeRan, BridgeWorkspaceAutomation};
use super::calculation::{BridgeLine, BridgeLineSetup};
use super::chart::{BridgeChart, BridgeChartSetup};
use super::database::{
    BridgeCell, BridgeComputed, BridgeDatabase, BridgeFieldKind, BridgeFieldTotal, BridgeFilter,
    BridgeGroup, BridgeGroupUnit, BridgeLayout, BridgeNumberFormat, BridgeRow, BridgeSort,
    BridgeTab, BridgeTotal, filters, optional_fields, sorts,
};
use super::drawing::{BridgeDrawing, BridgeDrawingEdit, BridgeDrawingStyle};
use super::history::BridgeActor;
use super::media::BridgeMedia;
use super::role::{
    BridgeAgentRole, BridgeRole, BridgeRoleAllows, BridgeRoleSetup, BridgeSensitive, role_id,
};
use super::section::{BridgeParagraph, BridgeSectionEdit};

use crate::subscriptions::ViewOutcome;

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
    DeleteTable,
    RenameDatabase,
    SetTableIcon,
    AddField,
    RenameField,
    SetFieldFormula,
    SetFieldKind,
    SetFieldFormat,
    RemoveField,
    SetFieldLink,
    AddOption,
    SetOption,
    RemoveOption,
    AddRow,
    RemoveRow,
    MoveRow,
    SetCell,
    SetFirstCell,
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

impl BridgeTextStyle {
    pub(crate) fn to_core(self) -> TextStyle {
        match self {
            Self::Paragraph => TextStyle::Paragraph,
            Self::Heading1 => TextStyle::Heading(1),
            Self::Heading2 => TextStyle::Heading(2),
            Self::Heading3 => TextStyle::Heading(3),
            Self::Bullet => TextStyle::Bullet,
            Self::Numbered => TextStyle::Numbered,
            Self::Todo => TextStyle::Todo { done: false },
            Self::Done => TextStyle::Todo { done: true },
            Self::Quote => TextStyle::Quote,
            Self::Toggle => TextStyle::Toggle { open: true },
            Self::Folded => TextStyle::Toggle { open: false },
        }
    }

    pub(crate) fn of(style: TextStyle) -> Self {
        match style {
            TextStyle::Heading(1) => Self::Heading1,
            TextStyle::Heading(2) => Self::Heading2,
            TextStyle::Heading(_) => Self::Heading3,
            TextStyle::Bullet => Self::Bullet,
            TextStyle::Numbered => Self::Numbered,
            TextStyle::Todo { done: false } => Self::Todo,
            TextStyle::Todo { done: true } => Self::Done,
            TextStyle::Quote => Self::Quote,
            TextStyle::Toggle { open: true } => Self::Toggle,
            TextStyle::Toggle { open: false } => Self::Folded,
            TextStyle::Paragraph => Self::Paragraph,
        }
    }
}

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
    pub link: Option<String>,
    pub color: i64,
    pub option: Option<String>,
    pub cell: Option<BridgeCell>,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApplied {
    pub action: String,
    pub area: Option<String>,
    pub page: Option<String>,
    pub block: Option<String>,
    pub view: Option<String>,
    pub field: Option<String>,
    pub row: Option<String>,
    pub option: Option<String>,
    pub tab: Option<String>,
    pub elements: Vec<String>,
    pub line: Option<String>,
    pub automation: Option<String>,
    pub role: Option<String>,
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
    Database,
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
    App,
    Apps,
    Proposals,
    AgentRoles,
    AgentGrants,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDependentKind {
    Chart,
    Calculation,
    OwnAutomation,
    WorkspaceAutomation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDependent {
    pub kind: BridgeDependentKind,
    pub name: String,
}

impl BridgeDependent {
    pub(crate) fn of(dependent: Dependent) -> Self {
        let (kind, name) = match dependent {
            Dependent::Chart(name) => (BridgeDependentKind::Chart, name),
            Dependent::Calculation(name) => (BridgeDependentKind::Calculation, name),
            Dependent::OwnAutomation(name) => (BridgeDependentKind::OwnAutomation, name),
            Dependent::WorkspaceAutomation(name) => {
                (BridgeDependentKind::WorkspaceAutomation, name)
            }
        };
        Self { kind, name }
    }
}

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
    pub within: Option<BridgeFilter>,
    pub group_unit: Option<BridgeGroupUnit>,
    pub search: Option<String>,
    pub totals: Vec<BridgeFieldTotal>,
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
    pub thread: Option<String>,
    pub sensitive: Option<BridgeSensitive>,
    pub at: i64,
    pub description: String,
}

impl BridgeProposal {
    pub(crate) fn of(proposal: Proposal) -> Self {
        Self {
            id: proposal.id.to_string(),
            actor: BridgeActor::of(&proposal.actor),
            thread: match &proposal.actor {
                Actor::Agent { thread, .. } => Some(thread.clone()),
                _ => None,
            },
            sensitive: proposal
                .steps
                .iter()
                .find_map(|step| liquid_core::sensitive_kind(&step.mutation))
                .map(BridgeSensitive::of),
            at: proposal.at,
            description: proposal.description,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeGrantState {
    Requested,
    Allowed,
    Denied,
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentGrant {
    pub thread: String,
    pub profile: String,
    pub role: Option<String>,
    pub area: Option<String>,
    pub expires: Option<i64>,
    pub state: BridgeGrantState,
}

impl BridgeAgentGrant {
    pub(crate) fn of(grant: AgentGrant) -> Self {
        Self {
            thread: grant.thread,
            profile: grant.profile.as_str().to_string(),
            role: grant.role.map(|role| role.to_string()),
            area: grant.area.map(|area| area.to_string()),
            expires: grant.expires,
            state: match grant.state {
                GrantState::Requested => BridgeGrantState::Requested,
                GrantState::Allowed => BridgeGrantState::Allowed,
                GrantState::Denied => BridgeGrantState::Denied,
                GrantState::Revoked => BridgeGrantState::Revoked,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTable {
    pub id: String,
    pub area: String,
    pub name: String,
    pub icon: String,
    pub protected: bool,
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
    Unknown,
}

impl BridgeBlockKind {
    pub(crate) fn of(kind: BlockKind) -> Self {
        match kind {
            BlockKind::Section => Self::Section,
            BlockKind::Database => Self::Database,
            BlockKind::Code => Self::Code,
            BlockKind::Media => Self::Media,
            BlockKind::Whiteboard => Self::Whiteboard,
            BlockKind::Calculation => Self::Calculation,
            BlockKind::Chart => Self::Chart,
            BlockKind::Math => Self::Math,
            BlockKind::App => Self::App,
            BlockKind::Unknown(_) => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeView {
    pub id: String,
    pub block: String,
    pub title: String,
    pub kind: BridgeBlockKind,
    pub kind_name: Option<String>,
    pub tabs: Vec<BridgeTab>,
    pub tile: Option<BridgeTile>,
}

impl BridgeView {
    pub(crate) fn of(view: liquid_core::View) -> Self {
        let kind_name = match &view.kind {
            BlockKind::Unknown(name) => Some(name.clone()),
            _ => None,
        };
        Self {
            id: view.id.to_string(),
            block: view.block.to_string(),
            title: view.title,
            kind: BridgeBlockKind::of(view.kind),
            kind_name,
            tabs: view.tabs.iter().map(BridgeTab::of).collect(),
            tile: view.tile.map(BridgeTile::of),
        }
    }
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

impl BridgeAppView {
    pub(crate) fn of(outcome: ViewOutcome) -> Self {
        let (kind, text) = match outcome {
            ViewOutcome::Tree(text) => (BridgeAppViewKind::Tree, text),
            ViewOutcome::Refused(text) => (BridgeAppViewKind::Refused, text),
            ViewOutcome::Crashed(text) => (BridgeAppViewKind::Crashed, text),
        };
        Self { kind, text }
    }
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

impl BridgeApp {
    pub(crate) fn of(summary: liquid_core::AppSummary) -> Self {
        Self {
            draft: summary.draft.map(|draft| BridgeAppDraft {
                files: draft
                    .files
                    .into_iter()
                    .map(|(path, text)| BridgeAppFile { path, text })
                    .collect(),
                check: draft.check,
                author: draft.author.as_ref().map(BridgeActor::of),
                thread: draft.thread,
                changes: draft
                    .changes
                    .into_iter()
                    .map(|change| BridgeAppChange {
                        path: change.path,
                        kind: match change.kind {
                            liquid_core::ChangeKind::Added => BridgeAppChangeKind::Added,
                            liquid_core::ChangeKind::Changed => BridgeAppChangeKind::Changed,
                            liquid_core::ChangeKind::Removed => BridgeAppChangeKind::Removed,
                        },
                        patch: change.patch,
                    })
                    .collect(),
                connections: draft
                    .connections
                    .into_iter()
                    .map(|connection| BridgeDraftConnection {
                        alias: connection.alias,
                        table: connection.table.map(|table| {
                            connection.table_name.unwrap_or_else(|| table.to_string())
                        }),
                    })
                    .collect(),
            }),
            versions: summary
                .versions
                .into_iter()
                .map(|version| BridgeAppVersion {
                    number: i64::from(version.number),
                    action: version.action.to_string(),
                    at: version.at,
                    author: version.author.as_ref().map(BridgeActor::of),
                    summary: version.summary,
                    in_use: version.in_use,
                })
                .collect(),
            actions: summary
                .actions
                .into_iter()
                .map(|action| BridgeAppAction {
                    name: action.name,
                    description: action.description,
                })
                .collect(),
            connections: summary
                .connections
                .into_iter()
                .map(|connection| BridgeAppConnection {
                    alias: connection.alias,
                    table: connection.table.map(|table| table.to_string()),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFound {
    Page,
    Table,
    Text,
    Source,
    Row,
    Media,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHit {
    pub found: BridgeFound,
    pub id: String,
    pub page: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeTile {
    pub column: u8,
    pub span: u8,
    pub rows: Option<u16>,
}

impl BridgeTile {
    pub(crate) fn of(tile: Tile) -> Self {
        Self {
            column: tile.column,
            span: tile.span,
            rows: tile.rows,
        }
    }

    fn to_core(self) -> Tile {
        Tile {
            column: self.column,
            span: self.span,
            rows: self.rows,
        }
    }
}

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
    pub rows: Vec<BridgeRow>,
    pub groups: Vec<BridgeGroup>,
    pub hits: Vec<BridgeHit>,
    pub tables: Vec<BridgeTable>,
    pub shown: Vec<BridgeShown>,
    pub icon: Option<String>,
    pub lines: Vec<BridgeLine>,
    pub totals: Vec<BridgeComputed>,
    pub chart: Option<BridgeChart>,
    pub follows: Vec<BridgeResource>,
    pub automations: Vec<BridgeWorkspaceAutomation>,
    pub roles: Vec<BridgeRole>,
    pub allows: Vec<BridgeRoleAllows>,
    pub dependents: Vec<BridgeDependent>,
    pub apps: Vec<BridgeAppEntry>,
    pub app: Option<BridgeApp>,
    pub proposals: Vec<BridgeProposal>,
    pub agent_roles: Vec<BridgeAgentRole>,
    pub agent_grants: Vec<BridgeAgentGrant>,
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
    Roles,
    Proposals,
    Reviews,
    Capabilities,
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

pub(crate) fn follows(uses: &[liquid_core::Used]) -> Vec<BridgeResource> {
    uses.iter()
        .map(|used| match used {
            liquid_core::Used::Table(table) => BridgeResource {
                kind: BridgeResourceKind::Table,
                area: None,
                page: None,
                block: Some(table.to_string()),
            },
            liquid_core::Used::Block(page, block) => BridgeResource {
                kind: BridgeResourceKind::Block,
                area: None,
                page: Some(page.to_string()),
                block: Some(block.to_string()),
            },
        })
        .collect()
}

pub(crate) fn message(error: Error) -> String {
    match error {
        Error::NoGrant => "Allow this thread in Liquid's Chat first.".into(),
        Error::NotAllowed => "not allowed".into(),
        Error::NotFound => "not found".into(),
        Error::OutOfRange => "text position out of range".into(),
        Error::NoChange => "the write changes nothing".into(),
        Error::NoCheck => "Check this draft first.".into(),
        Error::SectionBoundary => "a Section starts here".into(),
        Error::WrongKind => "the value is not of its kind or not valid".into(),
        Error::TooMany => "it holds the most it may".into(),
        Error::TooLong => "no more fit at this spot; move one of its neighbors first".into(),
        Error::Nested => "a Page cannot move inside itself".into(),
        Error::Limit(limit) => format!("{} is reached: it allows {}", limit.name, limit.value),
        Error::TooLarge => format!(
            "a file can be at most 5 GiB; a Page holds at most {} MiB, so move some of its Blocks elsewhere",
            liquid_core::MAX_PAGE_BYTES >> 20
        ),
        Error::Formula { at } => format!("the formula can't be read from character {}", at + 1),
        Error::Denied { capability, table } => {
            format!("its Role allows no {capability} on “{table}”")
        }
        Error::Changed => "the file changed while it was added; add it again".into(),
        Error::Conflict => {
            "a later change touched the same thing; restore a version instead".into()
        }
        Error::Purged => "its content was deleted for good".into(),
        Error::Random => "the random source failed".into(),
        Error::Refused(message)
        | Error::Document(message)
        | Error::Storage(message)
        | Error::App(message) => message,
    }
}

pub(crate) fn id<T>(
    text: &Option<String>,
    parse: fn(&str) -> Option<T>,
    what: &str,
) -> Result<T, String> {
    text.as_deref()
        .and_then(parse)
        .ok_or_else(|| format!("{what} is missing or no identity"))
}

fn optional_id<T>(
    text: &Option<String>,
    parse: fn(&str) -> Option<T>,
    what: &str,
) -> Result<Option<T>, String> {
    text.as_ref().map(|_| id(text, parse, what)).transpose()
}

impl BridgeMutation {
    fn line_setup(&self) -> Result<liquid_core::LineSetup, String> {
        Ok(self
            .line_setup
            .as_ref()
            .ok_or("line_setup is missing")?
            .to_core())
    }

    fn role_setup(&self) -> Result<liquid_core::RoleSetup, String> {
        self.role_setup
            .as_ref()
            .ok_or("role_setup is missing")?
            .to_core()
    }

    fn automation_setup(&self) -> Result<liquid_core::AutomationSetup, String> {
        self.automation_setup
            .as_ref()
            .ok_or("automation_setup is missing")?
            .to_core()
    }

    fn place<T>(&self, parse: fn(&str) -> Option<T>) -> Result<Place<T>, String> {
        match (self.last, optional_id(&self.after, parse, "after")?) {
            (true, Some(_)) => Err("after and last cannot both be set".into()),
            (true, None) => Ok(Place::Last),
            (false, Some(after)) => Ok(Place::After(after)),
            (false, None) => Ok(Place::First),
        }
    }
}

pub(crate) fn units(value: i64, what: &str) -> Result<usize, String> {
    usize::try_from(value).map_err(|_| format!("{what} is negative"))
}

impl BridgeMutation {
    pub(crate) fn to_core(&self) -> Result<Mutation, String> {
        let text = || {
            self.text
                .clone()
                .ok_or_else(|| "text is missing".to_string())
        };
        let page = || id(&self.page, PageId::parse, "page");
        let block = || id(&self.block, BlockId::parse, "block");
        let field = || id(&self.field, FieldId::parse, "field");
        let option = || id(&self.option, OptionId::parse, "option");
        let row = || id(&self.row, RowId::parse, "row");
        let view = || id(&self.view, ViewId::parse, "view");
        let tab = || id(&self.tab, TabId::parse, "tab");
        let automation = || id(&self.automation, AutomationId::parse, "automation");
        let tabs = || {
            self.tabs
                .iter()
                .map(BridgeTab::to_core)
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(match self.kind {
            BridgeMutationKind::RenameWorkspace => Mutation::RenameWorkspace { name: text()? },
            BridgeMutationKind::SetWorkspaceIcon => Mutation::SetWorkspaceIcon { icon: text()? },
            BridgeMutationKind::CreateArea => Mutation::CreateArea {
                name: text()?,
                id: optional_id(&self.id, AreaId::parse, "id")?,
            },
            BridgeMutationKind::RenameArea => Mutation::RenameArea {
                area: id(&self.area, AreaId::parse, "area")?,
                name: text()?,
            },
            BridgeMutationKind::CreatePage => Mutation::CreatePage {
                area: id(&self.area, AreaId::parse, "area")?,
                parent: optional_id(&self.parent, PageId::parse, "parent")?,
                title: text()?,
                id: optional_id(&self.id, PageId::parse, "id")?,
            },
            BridgeMutationKind::DuplicatePage => Mutation::DuplicatePage {
                page: id(&self.page, PageId::parse, "page")?,
                template: self.on,
                id: optional_id(&self.id, PageId::parse, "id")?,
            },
            BridgeMutationKind::DeletePage => Mutation::DeletePage {
                page: id(&self.page, PageId::parse, "page")?,
            },
            BridgeMutationKind::MovePage => Mutation::MovePage {
                page: id(&self.page, PageId::parse, "page")?,
                parent: optional_id(&self.parent, PageId::parse, "parent")?,
                place: match optional_id(&self.after, PageId::parse, "after")? {
                    Some(after) => Place::After(after),
                    None => Place::Last,
                },
            },
            BridgeMutationKind::CopyBlock => Mutation::CopyBlock {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                source: id(&self.source, PageId::parse, "source")?,
                view: id(&self.view, ViewId::parse, "view")?,
            },
            BridgeMutationKind::CreatePageFrom => Mutation::CreatePageFrom {
                area: id(&self.area, AreaId::parse, "area")?,
                parent: optional_id(&self.parent, PageId::parse, "parent")?,
                template: id(&self.template, PageId::parse, "template")?,
                id: optional_id(&self.id, PageId::parse, "id")?,
            },
            BridgeMutationKind::InsertTemplate => Mutation::InsertTemplate {
                page: id(&self.page, PageId::parse, "page")?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                template: id(&self.template, PageId::parse, "template")?,
            },
            BridgeMutationKind::RenamePage => Mutation::RenamePage {
                page: id(&self.page, PageId::parse, "page")?,
                title: text()?,
            },
            BridgeMutationKind::SetPageIcon => Mutation::SetPageIcon {
                page: id(&self.page, PageId::parse, "page")?,
                icon: text()?,
            },
            BridgeMutationKind::AddSection => Mutation::AddSection {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                text: text()?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::EditSection => Mutation::EditSection {
                page: page()?,
                block: block()?,
                edits: self
                    .edits
                    .iter()
                    .map(BridgeSectionEdit::to_core)
                    .collect::<Result<_, _>>()?,
            },
            BridgeMutationKind::BreakSection => Mutation::BreakSection {
                page: page()?,
                view: view()?,
                at: units(self.at, "at")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::JoinSection => Mutation::JoinSection {
                page: page()?,
                view: view()?,
            },
            BridgeMutationKind::EditText => Mutation::EditText {
                page: id(&self.page, PageId::parse, "page")?,
                block: id(&self.block, BlockId::parse, "block")?,
                at: units(self.at, "at")?,
                delete: units(self.delete, "delete")?,
                insert: text()?,
            },
            BridgeMutationKind::RemoveView => Mutation::RemoveView {
                page: id(&self.page, PageId::parse, "page")?,
                view: id(&self.view, ViewId::parse, "view")?,
            },
            BridgeMutationKind::RemoveViews => Mutation::RemoveViews {
                page: page()?,
                first: view()?,
                last: id(&self.last_view, ViewId::parse, "last view")?,
            },
            BridgeMutationKind::SetTile => Mutation::SetTile {
                page: page()?,
                view: view()?,
                tile: self.tile.map(BridgeTile::to_core),
            },
            BridgeMutationKind::MoveViews => Mutation::MoveViews {
                page: page()?,
                first: view()?,
                last: id(&self.last_view, ViewId::parse, "last view")?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
            },
            BridgeMutationKind::AddTab => Mutation::AddTab {
                page: page()?,
                view: view()?,
                after: optional_id(&self.after, TabId::parse, "after")?,
                setup: Box::new(self.tabs.first().ok_or("tabs is empty")?.to_core()?),
            },
            BridgeMutationKind::RenameTab => Mutation::RenameTab {
                page: page()?,
                view: view()?,
                tab: tab()?,
                name: text()?,
            },
            BridgeMutationKind::SetTabLayout => Mutation::SetTabLayout {
                page: page()?,
                view: view()?,
                tab: tab()?,
                layout: self.layout.to_core(),
            },
            BridgeMutationKind::SetTabCards => Mutation::SetTabCards {
                page: page()?,
                view: view()?,
                tab: tab()?,
                cards: optional_fields(&self.card_fields)?,
            },
            BridgeMutationKind::SetTabWeek => Mutation::SetTabWeek {
                page: page()?,
                view: view()?,
                tab: tab()?,
                week: self.on,
            },
            BridgeMutationKind::SetTabGroupUnit => Mutation::SetTabGroupUnit {
                page: page()?,
                view: view()?,
                tab: tab()?,
                unit: self
                    .group_unit
                    .ok_or("the group unit is missing")?
                    .to_core(),
            },
            BridgeMutationKind::SetTabGroup => Mutation::SetTabGroup {
                page: page()?,
                view: view()?,
                tab: tab()?,
                group: optional_id(&self.field, FieldId::parse, "field")?,
            },
            BridgeMutationKind::SetTabDate => Mutation::SetTabDate {
                page: page()?,
                view: view()?,
                tab: tab()?,
                date: optional_id(&self.field, FieldId::parse, "field")?,
            },
            BridgeMutationKind::SetTabSort => Mutation::SetTabSort {
                page: page()?,
                view: view()?,
                tab: tab()?,
                sorts: sorts(&self.sorts)?,
            },
            BridgeMutationKind::SetTabFilter => Mutation::SetTabFilter {
                page: page()?,
                view: view()?,
                tab: tab()?,
                filters: filters(&self.filters)?,
            },
            BridgeMutationKind::SetTabTotal => Mutation::SetTabTotal {
                page: page()?,
                view: view()?,
                tab: tab()?,
                field: field()?,
                total: self.total.map(|total| total.to_core(self.text.as_deref())),
            },
            BridgeMutationKind::SetTabFolded => Mutation::SetTabFolded {
                page: page()?,
                view: view()?,
                tab: tab()?,
                folded: self.tabs.first().ok_or("tabs is empty")?.to_core()?.folded,
            },
            BridgeMutationKind::MoveTab => Mutation::MoveTab {
                page: page()?,
                view: view()?,
                tab: tab()?,
                after: optional_id(&self.after, TabId::parse, "after")?,
            },
            BridgeMutationKind::RemoveTab => Mutation::RemoveTab {
                page: page()?,
                view: view()?,
                tab: tab()?,
            },
            BridgeMutationKind::TurnIntoCode => Mutation::TurnIntoCode {
                page: page()?,
                view: view()?,
                at: units(self.at, "at")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::TurnIntoText => Mutation::TurnIntoText {
                page: page()?,
                block: block()?,
            },
            BridgeMutationKind::TurnIntoMath => Mutation::TurnIntoMath {
                page: page()?,
                view: view()?,
                at: units(self.at, "at")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::PasteMarkdown => Mutation::PasteMarkdown {
                page: page()?,
                view: view()?,
                at: units(self.at, "at")?,
                text: text()?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::SetCodeLanguage => Mutation::SetCodeLanguage {
                page: page()?,
                block: block()?,
                language: text()?,
            },
            BridgeMutationKind::AddMediaBlock => Mutation::AddMediaBlock {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                name: text()?,
                media_type: self.media_type.clone().unwrap_or_default(),
                attachment: id(&self.attachment, AttachmentId::parse, "attachment")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::AddWhiteboardBlock => Mutation::AddWhiteboardBlock {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::AddCalculationBlock => Mutation::AddCalculationBlock {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::AddChartBlock => Mutation::AddChartBlock {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::SetChart => Mutation::SetChart {
                page: page()?,
                block: block()?,
                setup: self.chart.as_ref().ok_or("chart is missing")?.to_core()?,
            },
            BridgeMutationKind::AddLine => Mutation::AddLine {
                page: page()?,
                block: block()?,
                after: optional_id(&self.after, LineId::parse, "after")?,
                line: self.line_setup()?,
            },
            BridgeMutationKind::SetLine => Mutation::SetLine {
                page: page()?,
                block: block()?,
                line: id(&self.line, LineId::parse, "line")?,
                setup: self.line_setup()?,
            },
            BridgeMutationKind::RemoveLine => Mutation::RemoveLine {
                page: page()?,
                block: block()?,
                line: id(&self.line, LineId::parse, "line")?,
            },
            BridgeMutationKind::SetDrawingStyle => Mutation::SetDrawingStyle {
                page: page()?,
                block: block()?,
                style: self
                    .drawing_style
                    .ok_or("drawing_style is missing")?
                    .to_core(),
            },
            BridgeMutationKind::EditDrawing => {
                let (add, change, remove) = self
                    .drawing
                    .as_ref()
                    .ok_or("drawing is missing")?
                    .to_core()?;
                Mutation::EditDrawing {
                    page: page()?,
                    block: block()?,
                    add,
                    change,
                    remove,
                }
            }
            BridgeMutationKind::AddDatabaseBlock => Mutation::AddDatabaseBlock {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                name: text()?,
                layout: self.layout.to_core(),
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::DuplicateTable => Mutation::DuplicateTable {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                table: block()?,
                name: text()?,
                tabs: tabs()?,
                id: optional_id(&self.id, ViewId::parse, "id")?,
            },
            BridgeMutationKind::CreateTable => Mutation::CreateTable {
                area: id(&self.area, AreaId::parse, "area")?,
                name: text()?,
                id: optional_id(&self.id, BlockId::parse, "id")?,
            },
            BridgeMutationKind::AddTableView => Mutation::AddTableView {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                table: block()?,
                title: text()?,
                tabs: tabs()?,
            },
            BridgeMutationKind::AddAppView => Mutation::AddAppView {
                page: page()?,
                after: optional_id(&self.after, ViewId::parse, "after")?,
                app: block()?,
                title: text()?,
            },
            BridgeMutationKind::RenameView => Mutation::RenameView {
                page: page()?,
                view: id(&self.view, ViewId::parse, "view")?,
                title: text()?,
            },
            BridgeMutationKind::SetViewTable => Mutation::SetViewTable {
                page: page()?,
                view: id(&self.view, ViewId::parse, "view")?,
                table: block()?,
            },
            BridgeMutationKind::DeleteTable => Mutation::DeleteTable { block: block()? },
            BridgeMutationKind::RenameDatabase => Mutation::RenameDatabase {
                block: block()?,
                name: text()?,
            },
            BridgeMutationKind::SetTableIcon => Mutation::SetTableIcon {
                block: block()?,
                icon: text()?,
            },
            BridgeMutationKind::AddField => Mutation::AddField {
                block: block()?,
                place: self.place(FieldId::parse)?,
                name: text()?,
                kind: self.field_kind.ok_or("field kind is missing")?.to_core(),
            },
            BridgeMutationKind::SetFieldKind => Mutation::SetFieldKind {
                block: block()?,
                field: field()?,
                kind: self.field_kind.ok_or("field kind is missing")?.to_core(),
            },
            BridgeMutationKind::SetFieldFormat => Mutation::SetFieldFormat {
                block: block()?,
                field: field()?,
                format: self
                    .format
                    .as_ref()
                    .ok_or("the number format is missing")?
                    .to_core()?,
            },
            BridgeMutationKind::SetFieldFormula => Mutation::SetFieldFormula {
                block: block()?,
                field: field()?,
                formula: text()?,
            },
            BridgeMutationKind::RenameField => Mutation::RenameField {
                block: block()?,
                field: field()?,
                name: text()?,
            },
            BridgeMutationKind::RemoveField => Mutation::RemoveField {
                block: block()?,
                field: field()?,
            },
            BridgeMutationKind::SetFieldLink => Mutation::SetFieldLink {
                block: block()?,
                field: field()?,
                table: self
                    .link
                    .as_ref()
                    .map(|table| id(&Some(table.clone()), BlockId::parse, "table"))
                    .transpose()?,
            },
            BridgeMutationKind::AddOption => Mutation::AddOption {
                block: block()?,
                field: field()?,
                name: text()?,
                color: u8::try_from(self.color).map_err(|_| "color is out of range")?,
            },
            BridgeMutationKind::SetOption => Mutation::SetOption {
                block: block()?,
                field: field()?,
                option: option()?,
                name: text()?,
                color: u8::try_from(self.color).map_err(|_| "color is out of range")?,
            },
            BridgeMutationKind::RemoveOption => Mutation::RemoveOption {
                block: block()?,
                field: field()?,
                option: option()?,
            },
            BridgeMutationKind::AddRow => Mutation::AddRow {
                block: block()?,
                place: self.place(RowId::parse)?,
                cells: Vec::new(),
            },
            BridgeMutationKind::RemoveRow => Mutation::RemoveRow {
                block: block()?,
                row: row()?,
            },
            BridgeMutationKind::MoveRow => Mutation::MoveRow {
                block: block()?,
                row: row()?,
                place: self.place(RowId::parse)?,
                group: match &self.cell {
                    Some(cell) => Some((field()?, cell.to_core()?)),
                    None => None,
                },
            },
            BridgeMutationKind::SetCell => Mutation::SetCell {
                block: block()?,
                row: row()?,
                field: field()?,
                value: self.cell.as_ref().ok_or("cell is missing")?.to_core()?,
            },
            BridgeMutationKind::SetFirstCell => Mutation::SetFirstCell {
                block: block()?,
                row: row()?,
                field: field()?,
                kind: self.field_kind.ok_or("field kind is missing")?.to_core(),
                value: self.cell.as_ref().ok_or("cell is missing")?.to_core()?,
            },
            BridgeMutationKind::CreateAutomation => Mutation::CreateAutomation {
                setup: Box::new(self.automation_setup()?),
            },
            BridgeMutationKind::SetAutomation => Mutation::SetAutomation {
                automation: automation()?,
                setup: Box::new(self.automation_setup()?),
            },
            BridgeMutationKind::SetAutomationOn => Mutation::SetAutomationOn {
                automation: automation()?,
                on: self.on,
            },
            BridgeMutationKind::RemoveAutomation => Mutation::RemoveAutomation {
                automation: automation()?,
            },
            BridgeMutationKind::SetAutomationRole => Mutation::SetAutomationRole {
                automation: automation()?,
                role: role_id(&self.role)?,
            },
            BridgeMutationKind::BindAppConnection => Mutation::BindAppConnection {
                page: page()?,
                block: block()?,
                alias: text()?,
                table: id(&self.table, BlockId::parse, "table")?,
            },
            BridgeMutationKind::UnbindAppConnection => Mutation::UnbindAppConnection {
                page: page()?,
                block: block()?,
                alias: text()?,
            },
            BridgeMutationKind::SetAppDraftConnection => Mutation::SetAppDraftConnection {
                page: page()?,
                block: block()?,
                alias: text()?,
                table: id(&self.table, BlockId::parse, "table")?,
            },
            BridgeMutationKind::RemoveAppDraftConnection => Mutation::RemoveAppDraftConnection {
                page: page()?,
                block: block()?,
                alias: text()?,
            },
            BridgeMutationKind::SetAppDraftFile => Mutation::SetAppDraftFile {
                page: page()?,
                block: block()?,
                path: self.path.clone().ok_or("path is missing")?,
                text: text()?,
            },
            BridgeMutationKind::RemoveAppDraftFile => Mutation::RemoveAppDraftFile {
                page: page()?,
                block: block()?,
                path: self.path.clone().ok_or("path is missing")?,
            },
            BridgeMutationKind::SetAppDraftCheck => Mutation::SetAppDraftCheck {
                page: page()?,
                block: block()?,
                summary: text()?,
            },
            BridgeMutationKind::SetAppDraftSummary => Mutation::SetAppDraftSummary {
                page: page()?,
                block: block()?,
                summary: text()?,
            },
            BridgeMutationKind::DiscardAppDraft => Mutation::DiscardAppDraft {
                page: page()?,
                block: block()?,
            },
            BridgeMutationKind::ApplyAppDraft => Mutation::ApplyAppDraft {
                page: page()?,
                block: block()?,
                number: u32::try_from(self.version).map_err(|error| error.to_string())?,
                confirm: self.confirm,
            },
            BridgeMutationKind::RestoreAppVersion => Mutation::RestoreAppVersion {
                page: page()?,
                block: block()?,
                number: u32::try_from(self.version).map_err(|error| error.to_string())?,
                confirm: self.confirm,
            },
            BridgeMutationKind::CreateRole => Mutation::CreateRole {
                setup: self.role_setup()?,
            },
            BridgeMutationKind::SetRole => Mutation::SetRole {
                role: role_id(&self.role)?,
                setup: self.role_setup()?,
            },
            BridgeMutationKind::RemoveRole => Mutation::RemoveRole {
                role: role_id(&self.role)?,
            },
            BridgeMutationKind::ProtectTable => Mutation::ProtectTable {
                table: block()?,
                roles: self
                    .roles
                    .iter()
                    .map(|role| role_id(&Some(role.clone())))
                    .collect::<Result<_, _>>()?,
            },
            BridgeMutationKind::UnprotectTable => Mutation::UnprotectTable { table: block()? },
            BridgeMutationKind::ProtectPage => Mutation::ProtectPage {
                page: page()?,
                roles: self
                    .roles
                    .iter()
                    .map(|role| role_id(&Some(role.clone())))
                    .collect::<Result<_, _>>()?,
            },
            BridgeMutationKind::UnprotectPage => Mutation::UnprotectPage { page: page()? },
            BridgeMutationKind::ProtectSource => Mutation::ProtectSource {
                source: id(&self.source, SourceId::parse, "source")?,
                roles: self
                    .roles
                    .iter()
                    .map(|role| role_id(&Some(role.clone())))
                    .collect::<Result<_, _>>()?,
            },
            BridgeMutationKind::UnprotectSource => Mutation::UnprotectSource {
                source: id(&self.source, SourceId::parse, "source")?,
            },
            BridgeMutationKind::SetAgentRole => Mutation::SetAgentRole {
                agent: AgentProfileId::new(self.agent.clone().ok_or("agent is missing")?),
                role: role_id(&self.role)?,
            },
        })
    }
}

impl BridgeResource {
    pub(crate) fn normalized(&self) -> Result<Self, String> {
        let area = || id(&self.area, AreaId::parse, "area").map(|area| Some(area.to_string()));
        let page = || id(&self.page, PageId::parse, "page").map(|page| Some(page.to_string()));
        let block =
            || id(&self.block, BlockId::parse, "block").map(|block| Some(block.to_string()));
        let (area, page, block) = match self.kind {
            BridgeResourceKind::Workspace | BridgeResourceKind::Areas => (None, None, None),
            BridgeResourceKind::Pages => (area()?, None, None),
            BridgeResourceKind::Views => (None, page()?, None),
            BridgeResourceKind::Block => (None, page()?, block()?),
            BridgeResourceKind::Tables
            | BridgeResourceKind::Apps
            | BridgeResourceKind::Automations
            | BridgeResourceKind::Roles
            | BridgeResourceKind::Proposals
            | BridgeResourceKind::Reviews
            | BridgeResourceKind::Capabilities => (None, None, None),
            BridgeResourceKind::Table | BridgeResourceKind::App => (None, None, block()?),
        };
        Ok(Self {
            kind: self.kind,
            area,
            page,
            block,
        })
    }

    pub(crate) fn of(changed: &Changed) -> Self {
        let (kind, area, page, block) = match changed {
            Changed::Workspace => (BridgeResourceKind::Workspace, None, None, None),
            Changed::Areas => (BridgeResourceKind::Areas, None, None, None),
            Changed::Pages(area) => (
                BridgeResourceKind::Pages,
                Some(area.to_string()),
                None,
                None,
            ),
            Changed::PageTitle(area, page) => (
                BridgeResourceKind::Pages,
                Some(area.to_string()),
                Some(page.to_string()),
                None,
            ),
            Changed::Views(page) => (
                BridgeResourceKind::Views,
                None,
                Some(page.to_string()),
                None,
            ),
            Changed::Block(page, block) => (
                BridgeResourceKind::Block,
                None,
                Some(page.to_string()),
                Some(block.to_string()),
            ),
            Changed::Tables => (BridgeResourceKind::Tables, None, None, None),
            Changed::Apps => (BridgeResourceKind::Apps, None, None, None),
            Changed::Automations => (BridgeResourceKind::Automations, None, None, None),
            Changed::Roles => (BridgeResourceKind::Roles, None, None, None),
            Changed::Proposals => (BridgeResourceKind::Proposals, None, None, None),
            Changed::Reviews => (BridgeResourceKind::Reviews, None, None, None),
            Changed::Capabilities => (BridgeResourceKind::Capabilities, None, None, None),
            Changed::Table(block) => (
                BridgeResourceKind::Table,
                None,
                None,
                Some(block.to_string()),
            ),
            Changed::App(block) => (BridgeResourceKind::App, None, None, Some(block.to_string())),
        };
        Self {
            kind,
            area,
            page,
            block,
        }
    }

    pub(crate) fn tree(&self) -> Self {
        match self.kind {
            BridgeResourceKind::Pages => Self {
                page: None,
                ..self.clone()
            },
            _ => self.clone(),
        }
    }

    pub(crate) fn page(&self) -> Option<&str> {
        matches!(
            self.kind,
            BridgeResourceKind::Views | BridgeResourceKind::Block
        )
        .then_some(self.page.as_deref())
        .flatten()
    }

    pub(crate) fn table(&self) -> Option<&str> {
        (self.kind == BridgeResourceKind::Table)
            .then_some(self.block.as_deref())
            .flatten()
    }
}

pub(crate) fn window(start: i64, limit: i64) -> Result<(usize, usize), String> {
    Ok((
        units(start, "start")?,
        units(limit.min(MAX_WINDOW), "limit")?,
    ))
}
