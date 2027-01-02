use liquid_app_runtime::SentTree;
use liquid_core::{
    Actor, AgentGrant, AgentProfileId, AppDraft, AppDrops, AppFontFamily, AppSummary, AppVersion,
    Applied, Area, BlockKind, ChangeKind, Created, Dependent, DiffLine, DraftChange, FieldLoss,
    GrantState, Heading, IdOffer, Loss, PageEntry, Proposal, RoleId, RowPlace, TableEntry,
    TextStyle, View,
};

use super::{Mirror, mirrors, same_kinds};
use crate::api::diff_lines::{BridgeDiffLines, BridgeFileLines};
use crate::api::events::BridgeFileChange;
use crate::api::role::BridgeAgentRole;
use crate::api::workspace::{
    BridgeAgentGrant, BridgeApp, BridgeAppDraft, BridgeAppDrops, BridgeAppFile, BridgeAppFonts,
    BridgeAppVersion, BridgeAppView, BridgeAppViewKind, BridgeApplied, BridgeArea, BridgeBlockKind,
    BridgeDeletion, BridgeDependent, BridgeDependentKind, BridgeDraftConnection, BridgeFieldLoss,
    BridgeGrantState, BridgeHeading, BridgeIdOffer, BridgeLoss, BridgePage, BridgeProposal,
    BridgeRowPage, BridgeTable, BridgeTableLoss, BridgeTextStyle, BridgeView,
};
use crate::convert::int;
use crate::subscriptions::ViewOutcome;
use meta_harness_core::FileChange;

same_kinds! {
    BridgeGrantState = GrantState { Requested, Allowed, Denied, Revoked, Unlinked }
}

fn agent_host(actor: &Actor) -> Option<String> {
    match actor {
        Actor::Agent { host, .. } if !host.is_empty() => Some(host.clone()),
        _ => None,
    }
}

fn count(lines: &[DiffLine], changed: fn(&DiffLine) -> bool) -> i64 {
    int(lines.iter().filter(|line| changed(line)).count())
}

mirrors! {
    (d: (Vec<liquid_core::PageId>,Vec<liquid_core::TableLoss>)) -> BridgeDeletion {pages:d.0.mirror(),tables:d.1.mirror()}
    (t: liquid_core::TableLoss) -> BridgeTableLoss {id,name,rows,written,shown,dependents}
    (area: Area) -> BridgeArea { id, name }
    (page: PageEntry) -> BridgePage { id, parent, title, icon, spelling, template, protected }
    (table: TableEntry) -> BridgeTable { id, area, name, icon, protected, template, app }
    (view: View) -> BridgeView {
        kind_name: match &view.kind {
            BlockKind::Unknown(name) => Some(name.clone()),
            _ => None,
        },
        tables: view
            .joined
            .as_ref()
            .map_or_else(Vec::new, |_| view.tables().to_vec())
            .mirror(),
        id, block, title, kind, tabs, tile,
    }
    (grant: AgentGrant) -> BridgeAgentGrant {
        offered: Vec::new(),
        linked: grant.link.is_some(),
        host, host_name, thread, profile, role, area, expires, state,
    }
    (role: (AgentProfileId, RoleId)) -> BridgeAgentRole {
        agent: role.0.to_string(),
        role: role.1.to_string(),
    }
    (proposal: Proposal) -> BridgeProposal {
        host: agent_host(&proposal.actor),
        thread: match &proposal.actor {
            Actor::Agent { thread, .. } => Some(thread.clone()),
            _ => None,
        },
        sensitive: proposal
            .steps
            .iter()
            .find_map(|step| liquid_core::sensitive_kind(&step.mutation))
            .mirror(),
        moves: proposal
            .steps
            .iter()
            .all(|step| matches!(step.mutation, liquid_core::Mutation::MoveRows { .. })),
        template: proposal.template().map(|from| from.template.to_string()),
        title: proposal.template().and_then(|from| from.title.map(str::to_owned)),
        area: proposal.template().map(|from| from.area.to_string()),
        under: None,
        joins: None,
        loss: None,
        id, actor, at, description,
    }
    (loss: Loss) -> BridgeLoss { mark, fields }
    (field: FieldLoss) -> BridgeFieldLoss { table, name, kind, links, formula, rows, shown }
    (heading: Heading) -> BridgeHeading { view, index, paragraph, line, level, text }
    (offer: IdOffer) -> BridgeIdOffer { prefix, numbered, column, from_column, new_numbers }
    (place: RowPlace) -> BridgeRowPage {
        moved_to: place.moved_to.map(|(table, _)| table.to_string()),
        page, area, table, row, title, written,
    }
    (family: AppFontFamily) -> BridgeAppFonts { key, fonts }
    (summary: AppSummary) -> BridgeApp { actions, connections, draft, versions }
    (drops: AppDrops) -> BridgeAppDrops { lost, mark }
    (version: AppVersion) -> BridgeAppVersion { number, action, at, author, summary, in_use }
    (change: DraftChange) -> BridgeFileLines {
        file: BridgeFileChange {
            shown: change.path.clone(),
            path: change.path,
            previous_path: None,
            status: match change.kind {
                ChangeKind::Added => FileChange::Added,
                ChangeKind::Changed => FileChange::Modified,
                ChangeKind::Removed => FileChange::Deleted,
            },
            added: count(&change.lines, DiffLine::is_added),
            removed: count(&change.lines, DiffLine::is_removed),
        },
        lines: BridgeDiffLines::of(&change.lines),
    }
    (draft: AppDraft) -> BridgeAppDraft {
        host: draft.author.as_ref().and_then(agent_host),
        files: draft
            .files
            .described()
            .into_iter()
            .map(|(path, text)| BridgeAppFile { path, text })
            .collect(),
        connections: draft
            .connections
            .into_iter()
            .map(|connection| BridgeDraftConnection {
                alias: connection.alias,
                table: connection
                    .table
                    .map(|table| connection.table_name.unwrap_or_else(|| table.to_string())),
            })
            .collect(),
        content, check, author, thread, changes,
    }
}

impl Mirror<BridgeBlockKind> for BlockKind {
    fn mirror(self) -> BridgeBlockKind {
        match self {
            Self::Section => BridgeBlockKind::Section,
            Self::Database => BridgeBlockKind::Database,
            Self::Code => BridgeBlockKind::Code,
            Self::Media => BridgeBlockKind::Media,
            Self::Whiteboard => BridgeBlockKind::Whiteboard,
            Self::Calculation => BridgeBlockKind::Calculation,
            Self::Chart => BridgeBlockKind::Chart,
            Self::Math => BridgeBlockKind::Math,
            Self::App => BridgeBlockKind::App,
            Self::Conversation => BridgeBlockKind::Conversation,
            Self::Embed => BridgeBlockKind::Embed,
            Self::Unknown(_) => BridgeBlockKind::Unknown,
        }
    }
}

impl Mirror<TextStyle> for BridgeTextStyle {
    fn mirror(self) -> TextStyle {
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
}

impl Mirror<BridgeTextStyle> for TextStyle {
    fn mirror(self) -> BridgeTextStyle {
        match self {
            Self::Paragraph => BridgeTextStyle::Paragraph,
            Self::Heading(1) => BridgeTextStyle::Heading1,
            Self::Heading(2) => BridgeTextStyle::Heading2,
            Self::Heading(_) => BridgeTextStyle::Heading3,
            Self::Bullet => BridgeTextStyle::Bullet,
            Self::Numbered => BridgeTextStyle::Numbered,
            Self::Todo { done: false } => BridgeTextStyle::Todo,
            Self::Todo { done: true } => BridgeTextStyle::Done,
            Self::Quote => BridgeTextStyle::Quote,
            Self::Toggle { open: true } => BridgeTextStyle::Toggle,
            Self::Toggle { open: false } => BridgeTextStyle::Folded,
        }
    }
}

impl Mirror<BridgeDependent> for Dependent {
    fn mirror(self) -> BridgeDependent {
        let (kind, name) = match self {
            Self::Table(table, name) => {
                return BridgeDependent {
                    kind: BridgeDependentKind::Table,
                    table: Some(table.mirror()),
                    name,
                };
            }
            Self::Formula(name) => (BridgeDependentKind::Formula, name),
            Self::Link(name) => (BridgeDependentKind::Link, name),
            Self::App(name) => (BridgeDependentKind::App, name),
            Self::Chart(name) => (BridgeDependentKind::Chart, name),
            Self::Calculation(name) => (BridgeDependentKind::Calculation, name),
            Self::View(name) => (BridgeDependentKind::View, name),
            Self::OwnAutomation(name) => (BridgeDependentKind::OwnAutomation, name),
            Self::WorkspaceAutomation(name) => (BridgeDependentKind::WorkspaceAutomation, name),
            Self::Unreadable => (BridgeDependentKind::Unreadable, String::new()),
        };
        BridgeDependent {
            kind,
            name,
            table: None,
        }
    }
}

impl ViewOutcome {
    pub(crate) fn mirror(self, sent: &mut SentTree) -> BridgeAppView {
        let (kind, text) = match self {
            Self::Tree(tree) => (BridgeAppViewKind::Tree, sent.text(&tree)),
            Self::Refused(text) => (BridgeAppViewKind::Refused, text),
            Self::Crashed(text) => (BridgeAppViewKind::Crashed, text),
        };
        BridgeAppView { kind, text }
    }
}

pub(crate) fn told(done: Option<liquid_core::Applied>) -> BridgeApplied {
    done.map_or_else(|| applied(String::new()), Mirror::mirror)
}

pub(crate) fn applied(action: String) -> BridgeApplied {
    BridgeApplied {
        action,
        area: None,
        page: None,
        block: None,
        view: None,
        at: None,
        field: None,
        row: None,
        rows: Vec::new(),
        option: None,
        tab: None,
        elements: Vec::new(),
        line: None,
        automation: None,
        role: None,
        comment: None,
        ran: Vec::new(),
        revision: 0,
    }
}

impl Mirror<BridgeApplied> for Applied {
    fn mirror(self) -> BridgeApplied {
        let mut answer = applied(self.action.mirror());
        answer.ran = self.ran.mirror();
        match self.created {
            Some(Created::Area(area)) => answer.area = Some(area.mirror()),
            Some(Created::Page(page)) => answer.page = Some(page.mirror()),
            Some(Created::Block { block, view }) => {
                answer.block = Some(block.mirror());
                answer.view = Some(view.mirror());
            }
            Some(Created::Caret { block, view, at }) => {
                answer.block = Some(block.mirror());
                answer.view = Some(view.mirror());
                answer.at = i64::try_from(at).ok();
            }
            Some(Created::Table(block) | Created::Code(block)) => {
                answer.block = Some(block.mirror());
            }
            Some(Created::Field(field)) => answer.field = Some(field.mirror()),
            Some(Created::Row(row)) => answer.row = Some(row.mirror()),
            Some(Created::Rows(rows)) => answer.rows = rows.mirror(),
            Some(Created::Option(option)) => answer.option = Some(option.mirror()),
            Some(Created::Tab(tab)) => answer.tab = Some(tab.mirror()),
            Some(Created::Line(line)) => answer.line = Some(line.mirror()),
            Some(Created::Automation(automation)) => answer.automation = Some(automation.mirror()),
            Some(Created::Role(role)) => answer.role = Some(role.mirror()),
            Some(Created::Comment(comment)) => answer.comment = Some(comment.mirror()),
            Some(Created::Elements(elements)) => answer.elements = elements.mirror(),
            Some(
                Created::Source(_)
                | Created::Sources(_)
                | Created::SourceTab(_)
                | Created::Proposal(_)
                | Created::Set(_)
                | Created::Cli(_)
                | Created::Folder(_),
            )
            | None => {}
        }
        answer
    }
}
