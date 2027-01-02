use automerge::ChangeHash;
use serde::{Deserialize, Serialize};

use crate::{
    ActionId, Actor, AreaId, AutomationId, BlockId, Mutation, Origin, PageId, ProposalId, SourceId,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Permission {
    Owner,
    Role(crate::RoleId),
    Agent {
        role: crate::RoleId,
        grant_role: crate::RoleId,
        area: Option<crate::AreaId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    CreateWorkspace,
    Mutation(Mutation),
    Run {
        automation: AutomationId,
        cause: Option<ActionId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped: Vec<crate::Skipped>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stopped: Option<crate::Broken>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<ActionId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filled: Option<crate::Filled>,
    },
    Revert {
        reverted: Vec<ActionId>,
        kind: RevertKind,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        copied: Vec<CopiedRun>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        passed: Vec<ActionId>,
        purged: bool,
    },
    Restore {
        page: PageId,
        to: ActionId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        copied: Vec<CopiedRun>,
    },
    Purge {
        target: Purge,
    },
    Purged {
        kind: String,
    },
    App {
        app: BlockId,
        action: String,
    },
    Proposed {
        proposal: ProposalId,
        description: String,
        targets: Vec<String>,
    },
    Denied {
        proposal: ProposalId,
        description: String,
        targets: Vec<String>,
    },
    Keep {
        kept: Vec<ActionId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiedRun {
    pub(crate) document: Document,
    pub(crate) from: (u64, String),
    pub(crate) made: (u64, String),
    pub(crate) count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevertKind {
    Revert,
    Undo,
    Redo,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Purge {
    Page(PageId),
    Table(BlockId),
    Source(SourceId),
    App(BlockId),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Document {
    Workspace,
    Area(AreaId),
    Page(PageId),
    Table(BlockId),
    App(BlockId),
    Source(SourceId),
    Code(BlockId),
    Comments(PageId),
}

impl Document {
    pub(crate) fn id(&self) -> Option<&str> {
        match self {
            Self::Workspace => None,
            Self::Area(area) => Some(area.as_str()),
            Self::Page(page) | Self::Comments(page) => Some(page.as_str()),
            Self::Table(block) | Self::App(block) | Self::Code(block) => Some(block.as_str()),
            Self::Source(source) => Some(source.as_str()),
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Workspace => "workspace".to_string(),
            Self::Area(area) => format!("area/{area}"),
            Self::Page(page) => format!("page/{page}"),
            Self::Table(table) => format!("table/{table}"),
            Self::App(app) => format!("app/{app}"),
            Self::Source(source) => format!("source/{source}"),
            Self::Code(code) => format!("code/{code}"),
            Self::Comments(page) => format!("comments/{page}"),
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        let Some((kind, id)) = key.split_once('/') else {
            return (key == "workspace").then_some(Self::Workspace);
        };
        match kind {
            "area" => AreaId::parse(id).map(Self::Area),
            "page" => PageId::parse(id).map(Self::Page),
            "table" => BlockId::parse(id).map(Self::Table),
            "app" => BlockId::parse(id).map(Self::App),
            "source" => SourceId::parse(id).map(Self::Source),
            "code" => BlockId::parse(id).map(Self::Code),
            "comments" => PageId::parse(id).map(Self::Comments),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: ActionId,
    pub actor: Actor,
    pub origin: Origin,
    pub permission: Permission,
    pub operation: Operation,
    pub changes: Vec<(Document, ChangeHash)>,
    pub heads: Vec<(Document, Vec<ChangeHash>)>,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub began: Option<i64>,
    pub approver: Option<Actor>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<crate::AgentTurn>,
}

impl Action {
    pub(crate) fn started(&self) -> i64 {
        self.began.unwrap_or(self.at)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum DateWriter {
    Person,
    Carried,
}

impl Action {
    pub(crate) fn date_writer(&self) -> Option<DateWriter> {
        if matches!(
            self.operation,
            Operation::Revert {
                kind: RevertKind::Undo | RevertKind::Redo,
                ..
            }
        ) && matches!(self.actor, Actor::Person(_))
        {
            return Some(DateWriter::Carried);
        }
        let Operation::Mutation(mutation) = &self.operation else {
            return None;
        };
        match mutation {
            Mutation::MoveRows { .. } => Some(DateWriter::Carried),
            Mutation::ImportTables { .. } | Mutation::ImportMarkdown { .. } => None,
            _ if !matches!(self.actor, Actor::Person(_)) => None,
            Mutation::DuplicateTable { .. }
            | Mutation::DuplicatePage { .. }
            | Mutation::CopyBlock { .. }
            | Mutation::InsertTemplate { .. }
            | Mutation::CreatePageFrom { .. }
            | Mutation::EditTemplate { .. } => Some(DateWriter::Carried),
            _ => Some(DateWriter::Person),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Header {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_writer: Option<DateWriter>,
    pub action: ActionId,
    pub actor: Actor,
    pub origin: Origin,
    pub permission: Permission,
}

impl Header {
    pub(crate) fn of(action: &Action, date_writer: Option<DateWriter>) -> Self {
        Self {
            date_writer,
            action: action.id.clone(),
            actor: action.actor.clone(),
            origin: action.origin.clone(),
            permission: action.permission.clone(),
        }
    }
}
