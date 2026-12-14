use liquid_core::{
    ActionId, Actor, AutomationId, BlockId, Entry, EntryQuery, Error, Origin, PageId, Permission,
    Purge, ReviewState, SourceId, Version,
};

use super::replica::LiquidWorkspace;
use super::workspace::{id, message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeActorKind {
    Person,
    Automation,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeActor {
    pub kind: BridgeActorKind,
    pub id: String,
    pub person: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeOrigin {
    App,
    Api,
    Automation,
    Cli,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEntryQuery {
    pub page: Option<String>,
    pub automation: Option<String>,
    pub origin: Option<BridgeOrigin>,
    pub before: Option<String>,
    pub block: Option<String>,
    pub agents: bool,
    pub to_review: bool,
    pub limit: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeVersionMarks {
    pub returning: Vec<String>,
    pub changing: Vec<String>,
    pub leaving: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeObjectChange {
    pub kind: String,
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEntry {
    pub actions: Vec<String>,
    pub at: i64,
    pub actor: BridgeActor,
    pub approver: Option<BridgeActor>,
    pub origin: BridgeOrigin,
    pub allowed_by: String,
    pub title: String,
    pub page: Option<String>,
    pub undone: bool,
    pub revertable: bool,
    pub purged: bool,
    pub deleted_table: Option<String>,
    pub deleted_page: Option<String>,
    pub deleted_source: Option<String>,
    pub to_review: bool,
    pub kept_by: Option<BridgeActor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePending {
    pub action: String,
    pub at: i64,
    pub actor: BridgeActor,
    pub title: String,
    pub pages: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReviewMarkKind {
    Block,
    Row,
    Cell,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewMark {
    pub kind: BridgeReviewMarkKind,
    pub action: String,
    pub block: String,
    pub row: Option<String>,
    pub field: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewMarks {
    pub created: Option<String>,
    pub marks: Vec<BridgeReviewMark>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHistory {
    pub entries: Vec<BridgeEntry>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeVersion {
    pub after: String,
    pub at: i64,
    pub actor: BridgeActor,
    pub save_point: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReverted {
    pub action: Option<String>,
    pub conflict: bool,
    pub purged: bool,
    pub later_action: Option<String>,
    pub later_title: Option<String>,
}

impl BridgeActor {
    pub(crate) fn of(actor: &Actor) -> Self {
        match actor {
            Actor::Person(person) => Self {
                kind: BridgeActorKind::Person,
                id: person.as_str().to_string(),
                person: None,
            },
            Actor::Automation(automation) => Self {
                kind: BridgeActorKind::Automation,
                id: automation.to_string(),
                person: None,
            },
            Actor::Agent {
                profile,
                for_person,
                ..
            } => Self {
                kind: BridgeActorKind::Agent,
                id: profile.to_string(),
                person: Some(for_person.as_str().to_string()),
            },
            Actor::App { caller, .. } => Self::of(caller),
        }
    }
}

impl BridgeOrigin {
    fn of(origin: &Origin) -> Self {
        match origin {
            Origin::Ui => Self::App,
            Origin::Api => Self::Api,
            Origin::Automation => Self::Automation,
            Origin::Cli => Self::Cli,
        }
    }

    fn to_core(self) -> Origin {
        match self {
            Self::App => Origin::Ui,
            Self::Api => Origin::Api,
            Self::Automation => Origin::Automation,
            Self::Cli => Origin::Cli,
        }
    }
}

fn role_name(roles: &[liquid_core::Role], role: &liquid_core::RoleId) -> String {
    roles
        .iter()
        .find(|kept| kept.id == *role)
        .map_or_else(|| "a deleted Role".into(), |kept| kept.setup.name.clone())
}

fn ids(texts: &[String]) -> Result<Vec<ActionId>, String> {
    texts
        .iter()
        .map(|text| id(&Some(text.clone()), ActionId::parse, "action"))
        .collect()
}

impl LiquidWorkspace {
    pub fn history(&self, asked: BridgeEntryQuery) -> Result<BridgeHistory, String> {
        let query = EntryQuery {
            page: asked
                .page
                .as_ref()
                .map(|_| id(&asked.page, PageId::parse, "page"))
                .transpose()?,
            actor: asked
                .automation
                .as_ref()
                .map(|_| id(&asked.automation, AutomationId::parse, "automation"))
                .transpose()?
                .map(Actor::Automation),
            origin: asked.origin.map(BridgeOrigin::to_core),
            before: asked
                .before
                .as_ref()
                .map(|_| id(&asked.before, ActionId::parse, "before"))
                .transpose()?,
            block: asked
                .block
                .as_ref()
                .map(|_| id(&asked.block, BlockId::parse, "block"))
                .transpose()?,
            agents: asked.agents,
            to_review: asked.to_review,
            limit: usize::try_from(asked.limit.clamp(1, 500)).unwrap_or(1),
        };
        let mut inner = self.state()?;
        let listed = inner.workspace.entries(&query).map_err(message)?;
        let roles = inner.workspace.roles().map_err(message)?;
        let entries = listed
            .entries
            .into_iter()
            .map(|entry: Entry| BridgeEntry {
                actions: entry.actions.iter().map(ToString::to_string).collect(),
                at: entry.at,
                actor: BridgeActor::of(&entry.actor),
                approver: entry.approver.as_ref().map(BridgeActor::of),
                origin: BridgeOrigin::of(&entry.origin),
                allowed_by: match &entry.permission {
                    Permission::Owner => "Can manage".into(),
                    Permission::Role(role) => role_name(&roles, role),
                    Permission::Agent {
                        role, grant_role, ..
                    } => format!(
                        "{} and {}",
                        role_name(&roles, role),
                        role_name(&roles, grant_role)
                    ),
                },
                title: entry.title,
                page: entry.page.map(|page| page.to_string()),
                undone: entry.undone,
                revertable: entry.revertable,
                purged: entry.purged,
                deleted_table: entry.deleted_table.map(|table| table.to_string()),
                deleted_page: entry.deleted_page.map(|page| page.to_string()),
                deleted_source: entry.deleted_source.map(|source| source.to_string()),
                to_review: entry.review == Some(ReviewState::ToReview),
                kept_by: match &entry.review {
                    Some(ReviewState::Kept(actor)) => Some(BridgeActor::of(actor)),
                    _ => None,
                },
            })
            .collect();
        Ok(BridgeHistory {
            entries,
            more: listed.more,
        })
    }

    pub fn revert(&self, actions: Vec<String>) -> Result<BridgeReverted, String> {
        let actions = ids(&actions)?;
        let reverted = self.change(|workspace, actor| workspace.revert(actor, &actions));
        let answer = |action, conflict, purged| BridgeReverted {
            action,
            conflict,
            purged,
            later_action: None,
            later_title: None,
        };
        match reverted {
            Ok(action) => Ok(answer(Some(action), false, false)),
            Err(Error::Conflict) => {
                let later = self
                    .state()?
                    .workspace
                    .later_change(&actions)
                    .map_err(message)?;
                Ok(BridgeReverted {
                    later_action: later.as_ref().map(|(id, _)| id.to_string()),
                    later_title: later.map(|(_, title)| title),
                    ..answer(None, true, false)
                })
            }
            Err(Error::Purged) => Ok(answer(None, false, true)),
            Err(error) => Err(message(error)),
        }
    }

    pub fn to_review(&self) -> Result<Vec<BridgePending>, String> {
        let pending = self.state()?.workspace.to_review().map_err(message)?;
        Ok(pending
            .into_iter()
            .map(|item| BridgePending {
                action: item.action.to_string(),
                at: item.at,
                actor: BridgeActor::of(&item.actor),
                title: item.title,
                pages: item.pages.iter().map(ToString::to_string).collect(),
            })
            .collect())
    }

    pub fn review_marks(&self, page: String) -> Result<BridgeReviewMarks, String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let found = self
            .state()?
            .workspace
            .review_marks(&page)
            .map_err(message)?;
        let mark =
            |kind, action: ActionId, block: BlockId, row: Option<String>, field| BridgeReviewMark {
                kind,
                action: action.to_string(),
                block: block.to_string(),
                row,
                field,
            };
        let marks = found
            .blocks
            .into_iter()
            .map(|(block, action)| mark(BridgeReviewMarkKind::Block, action, block, None, None))
            .chain(found.rows.into_iter().map(|(block, row, action)| {
                mark(
                    BridgeReviewMarkKind::Row,
                    action,
                    block,
                    Some(row.to_string()),
                    None,
                )
            }))
            .chain(found.cells.into_iter().map(|(block, row, field, action)| {
                mark(
                    BridgeReviewMarkKind::Cell,
                    action,
                    block,
                    Some(row.to_string()),
                    Some(field.to_string()),
                )
            }))
            .chain(found.removed.into_iter().map(|(block, action)| {
                mark(BridgeReviewMarkKind::Removed, action, block, None, None)
            }))
            .collect();
        Ok(BridgeReviewMarks {
            created: found.created.map(|action| action.to_string()),
            marks,
        })
    }

    pub fn keep(&self, actions: Vec<String>) -> Result<(), String> {
        let actions = ids(&actions)?;
        match self.change(|workspace, actor| workspace.keep(actor, &actions)) {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(message(error)),
        }
    }

    pub fn entry_changes(&self, actions: Vec<String>) -> Result<Vec<BridgeObjectChange>, String> {
        let actions = ids(&actions)?;
        let changes = self.state()?.workspace.changes(&actions).map_err(message)?;
        Ok(changes
            .into_iter()
            .map(|change| BridgeObjectChange {
                kind: change.kind,
                name: change.name,
                before: change.before,
                after: change.after,
            })
            .collect())
    }

    pub fn undo(&self) -> Result<bool, String> {
        self.change_maybe(|workspace, actor| workspace.undo(actor))
    }

    pub fn redo(&self) -> Result<bool, String> {
        self.change_maybe(|workspace, actor| workspace.redo(actor))
    }

    pub fn version_marks(&self, page: String, to: String) -> Result<BridgeVersionMarks, String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let to = id(&Some(to), ActionId::parse, "version")?;
        let marks = self
            .state()?
            .workspace
            .version_marks(&page, &to)
            .map_err(message)?;
        let texts = |blocks: Vec<BlockId>| blocks.iter().map(ToString::to_string).collect();
        Ok(BridgeVersionMarks {
            returning: texts(marks.returning),
            changing: texts(marks.changing),
            leaving: i64::try_from(marks.leaving).unwrap_or(i64::MAX),
        })
    }

    pub fn versions(&self, page: String) -> Result<Vec<BridgeVersion>, String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let mut inner = self.state()?;
        let versions = inner.workspace.versions(&page).map_err(message)?;
        Ok(versions
            .into_iter()
            .map(|version: Version| BridgeVersion {
                after: version.after.to_string(),
                at: version.at,
                actor: BridgeActor::of(&version.actor),
                save_point: version.save_point,
            })
            .collect())
    }

    pub fn restore(&self, page: String, to: String) -> Result<(), String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let to = id(&Some(to), ActionId::parse, "version")?;
        self.change(|workspace, actor| workspace.restore(actor, &page, &to))
            .map(|_| ())
            .map_err(message)
    }

    pub fn purge(
        &self,
        page: Option<String>,
        table: Option<String>,
        source: Option<String>,
        app: Option<String>,
    ) -> Result<(), String> {
        let target = match (&page, &table, &source, &app) {
            (Some(_), None, None, None) => Purge::Page(id(&page, PageId::parse, "page")?),
            (None, Some(_), None, None) => Purge::Table(id(&table, BlockId::parse, "table")?),
            (None, None, Some(_), None) => Purge::Source(id(&source, SourceId::parse, "source")?),
            (None, None, None, Some(_)) => Purge::App(id(&app, BlockId::parse, "app")?),
            _ => return Err("purge one Page, Table, Source or App".into()),
        };
        self.change(|workspace, actor| workspace.purge(actor, &target))
            .map(|_| ())
            .map_err(message)
    }

    pub fn preview(&self, page: String, to: String) -> Result<LiquidWorkspace, String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let to = id(&Some(to), ActionId::parse, "version")?;
        let documents = self
            .state()?
            .workspace
            .version_documents(&page, &to)
            .map_err(message)?;
        LiquidWorkspace::version(documents)
    }
}
