use flutter_rust_bridge::frb;

use liquid_core::{ActionId, Error, PageId, Purge, Reverted, Workspace};

use super::files::BridgeTextSpan;
use super::moving::BridgeMovedSince;
use super::replica::LiquidWorkspace;
use super::workspace::BridgeResource;
use crate::given::{each_given, given};
use crate::message::message;
use crate::mirror::Mirror;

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
    pub host: Option<BridgeActorHost>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeActorHost {
    pub id: String,
    pub name: String,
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
pub struct BridgeLastEdit {
    pub at: i64,
    pub actor: BridgeActor,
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
    pub values_before: Vec<BridgeTextSpan>,
    pub values_after: Vec<BridgeTextSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProposedChanges {
    pub changes: Vec<BridgeObjectChange>,
    pub follows: Vec<BridgeResource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSkippedStep {
    pub step: i64,
    pub what: String,
    pub reason: String,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEntry {
    pub actions: Vec<String>,
    pub cursor: String,
    pub at: i64,
    pub actor: BridgeActor,
    pub approver: Option<BridgeActor>,
    pub quiet: bool,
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
    #[frb(default = "const []")]
    pub skipped: Vec<BridgeSkippedStep>,
    pub stopped: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePending {
    pub action: String,
    pub at: i64,
    pub actor: BridgeActor,
    pub title: String,
    pub pages: Vec<String>,
    #[frb(default = "const []")]
    pub tables: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReviewMarkKind {
    Block,
    Row,
    Cell,
    Removed,
    Field,
    Option,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewMark {
    pub kind: BridgeReviewMarkKind,
    pub action: String,
    pub block: String,
    pub row: Option<String>,
    pub field: Option<String>,
    pub option: Option<String>,
    #[frb(default = false)]
    pub added: bool,
    pub renamed_from: Option<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeRowVersion {
    pub text: bool,
    pub fields: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeLeft {
    pub cells: u32,
    pub texts: u32,
    pub blocks: u32,
    pub hidden: u32,
    pub views: u32,
    pub app_views: u32,
    pub purged: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReverted {
    pub action: Option<String>,
    pub conflict: bool,
    pub purged: bool,
    pub later_action: Option<String>,
    pub later_title: Option<String>,
    pub page: Option<String>,
    pub left: Option<BridgeLeft>,
    pub moved: Option<BridgeMovedSince>,
    pub work: Option<BridgeWorkTaken>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkTaken {
    pub work: Vec<BridgeWork>,
    pub mark: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWorkedOn {
    Field,
    Kind,
    Option,
    Row,
    Table,
    Block,
    View,
    Tab,
    App,
    Page,
    Area,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWork {
    pub what: BridgeWorkedOn,
    pub name: String,
    pub values: i64,
    pub shaped: bool,
    pub uses: i64,
    pub by: Vec<BridgeActor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRevertedAll {
    pub action: Option<String>,
    pub stayed: Vec<String>,
    pub left: Option<BridgeLeft>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChangeLine {
    pub title: String,
    pub actions: Vec<String>,
    pub places: i64,
    pub lost: i64,
    pub by: Vec<BridgeActor>,
    pub work: Vec<BridgeWork>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadChanges {
    pub actor: BridgeActor,
    pub at: i64,
    pub lines: Vec<BridgeChangeLine>,
    pub elsewhere: Vec<String>,
}

impl LiquidWorkspace {
    pub fn history(&self, asked: BridgeEntryQuery) -> Result<BridgeHistory, String> {
        let query = asked.to_core()?;
        let (listed, roles) =
            self.ask(|workspace| Ok((workspace.entries(&query)?, workspace.roles()?)))?;
        let entries = listed.entries.into_iter();
        Ok(BridgeHistory {
            entries: entries
                .map(|entry| BridgeEntry::of(entry, &roles))
                .collect(),
            more: listed.more,
        })
    }

    pub fn last_edit(&self, page: String) -> Result<Option<BridgeLastEdit>, String> {
        let page = given(&page, "page")?;
        let last = self.ask(|workspace| workspace.last_edit(&page))?;
        Ok(last.map(|(at, actor)| BridgeLastEdit {
            at,
            actor: actor.mirror(),
        }))
    }

    pub fn revert(
        &self,
        actions: Vec<String>,
        told: Option<String>,
    ) -> Result<BridgeReverted, String> {
        let actions = each_given(&actions, "action")?;
        let mut answer = BridgeReverted {
            action: None,
            conflict: false,
            purged: false,
            later_action: None,
            later_title: None,
            page: None,
            left: None,
            moved: None,
            work: None,
        };
        let told = told.as_deref();
        let mut asks = None;
        let done =
            self.change(
                |workspace, owner| match workspace.revert_told(owner, &actions, told)? {
                    Reverted::Applied(applied) => Ok(applied),
                    Reverted::Asks(taken) => {
                        asks = Some(taken);
                        Err(Error::Loses)
                    }
                },
            );
        match done {
            Ok(applied) => {
                answer.left = Some(applied.left.mirror());
                answer.action = Some(applied.action.mirror());
            }
            Err(Error::Conflict) => {
                answer.conflict = true;
                let page = self.ask(|workspace| workspace.page_holding(&actions))?;
                answer.page = page.map(Mirror::mirror);
                if let Some((id, title)) = self.ask(|workspace| workspace.later_change(&actions))? {
                    answer.later_action = Some(id.mirror());
                    answer.later_title = Some(title);
                }
            }
            Err(Error::MovedSince(since)) => answer.moved = Some((*since).mirror()),
            Err(Error::Purged) => answer.purged = true,
            Err(Error::Loses) => answer.work = asks.mirror(),
            Err(error) => return Err(message(error)),
        }
        Ok(answer)
    }

    pub fn work_reverted_with(
        &self,
        actions: Vec<String>,
    ) -> Result<Option<BridgeWorkTaken>, String> {
        let actions = each_given(&actions, "action")?;
        self.ask(|workspace| workspace.work_reverted_with(&actions))
            .map(Mirror::mirror)
    }

    pub fn revert_all(&self, actions: Vec<String>) -> Result<BridgeRevertedAll, String> {
        let actions = each_given(&actions, "action")?;
        let mut stayed = Vec::new();
        let done = self.change(|workspace, owner| {
            let done = workspace.revert_all(owner, &actions)?;
            stayed = done.stayed;
            done.applied.ok_or(Error::NoChange)
        });
        let (action, left) = match done {
            Ok(applied) => (Some(applied.action.mirror()), Some(applied.left.mirror())),
            Err(Error::NoChange) => (None, None),
            Err(error) => return Err(message(error)),
        };
        Ok(BridgeRevertedAll {
            action,
            stayed: stayed.mirror(),
            left,
        })
    }

    pub fn changes_to_review(&self, page: String) -> Result<Vec<BridgeThreadChanges>, String> {
        let page = given(&page, "page")?;
        self.ask(|workspace| workspace.changes_to_review(&page))
            .map(Mirror::mirror)
    }

    pub fn to_review(&self) -> Result<Vec<BridgePending>, String> {
        self.ask(|workspace| workspace.to_review())
            .map(Mirror::mirror)
    }

    pub fn review_marks(&self, page: String) -> Result<BridgeReviewMarks, String> {
        let page = given(&page, "page")?;
        self.ask(|workspace| workspace.review_marks(&page))
            .map(Mirror::mirror)
    }

    pub fn keep(&self, actions: Vec<String>) -> Result<(), String> {
        let actions = each_given(&actions, "action")?;
        self.change_maybe(|workspace, owner| workspace.keep(owner, &actions).map(Some))
            .map(drop)
    }

    pub fn entry_changes(&self, actions: Vec<String>) -> Result<Vec<BridgeObjectChange>, String> {
        let actions = each_given(&actions, "action")?;
        self.ask(|workspace| workspace.changes(&actions))
            .map(Mirror::mirror)
    }

    pub fn proposed_changes(&self, proposal: String) -> Result<BridgeProposedChanges, String> {
        let proposal = given(&proposal, "proposal")?;
        self.ask(|workspace| workspace.proposed_changes(&proposal))
            .map(Mirror::mirror)
    }

    pub fn undo(&self) -> Result<Option<BridgeLeft>, String> {
        let applied = self.change_maybe(|workspace, owner| workspace.undo(owner))?;
        Ok(applied.map(|applied| applied.left.mirror()))
    }

    pub fn redo(&self) -> Result<Option<BridgeLeft>, String> {
        let applied = self.change_maybe(|workspace, owner| workspace.redo(owner))?;
        Ok(applied.map(|applied| applied.left.mirror()))
    }

    pub fn version_marks(&self, page: String, to: String) -> Result<BridgeVersionMarks, String> {
        let (page, to) = version_at(&page, &to)?;
        self.ask(|workspace| workspace.version_marks(&page, &to))
            .map(Mirror::mirror)
    }

    pub fn restore(&self, page: String, to: String) -> Result<Option<BridgeLeft>, String> {
        let (page, to) = version_at(&page, &to)?;
        let applied =
            self.change_maybe(|workspace, owner| workspace.restore(owner, &page, &to).map(Some))?;
        Ok(applied.map(|applied| applied.left.mirror()))
    }

    pub fn row_version(&self, page: String, to: String) -> Result<BridgeRowVersion, String> {
        let (page, to) = version_at(&page, &to)?;
        self.ask(|workspace| workspace.row_version(&page, &to))
            .map(Mirror::mirror)
    }

    pub fn restore_fields(&self, page: String, to: String) -> Result<(), String> {
        let (page, to) = version_at(&page, &to)?;
        self.change(|workspace, owner| workspace.restore_fields(owner, &page, &to))
            .map(drop)
            .map_err(message)
    }

    pub fn purge(
        &self,
        page: Option<String>,
        table: Option<String>,
        source: Option<String>,
        app: Option<String>,
    ) -> Result<Option<String>, String> {
        let target = match (&page, &table, &source, &app) {
            (Some(page), None, None, None) => Purge::Page(given(page, "page")?),
            (None, Some(table), None, None) => Purge::Table(given(table, "table")?),
            (None, None, Some(source), None) => Purge::Source(given(source, "source")?),
            (None, None, None, Some(app)) => Purge::App(given(app, "app")?),
            _ => return Err("purge one Page, Table, Source or App".into()),
        };
        self.change(|workspace, owner| workspace.purge(owner, &target))
            .map_err(message)?;
        Ok(self.ask(Workspace::clear_log).err())
    }

    pub fn preview(&self, page: String, to: String) -> Result<LiquidWorkspace, String> {
        let (page, to) = version_at(&page, &to)?;
        let (documents, week_begins) = self.ask(|workspace| {
            let documents = workspace.version_documents(&page, &to)?;
            Ok((documents, workspace.week_begins()))
        })?;
        LiquidWorkspace::version(documents, week_begins)
    }
}

fn version_at(page: &String, to: &String) -> Result<(PageId, ActionId), String> {
    Ok((given(page, "page")?, given(to, "version")?))
}
