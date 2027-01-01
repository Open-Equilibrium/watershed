use flutter_rust_bridge::frb;

use liquid_core::{
    ActionId, Actor, Applied, Error, PageId, Purge, Restored, RevertKind, Workspace,
};

use super::database::BridgeSaid;
use super::moving::BridgeMovedSince;
use super::replica::LiquidWorkspace;
use super::workspace::BridgeResource;
use crate::beside::if_large;
use crate::given::{each_given, given};
use crate::message::message;
use crate::mirror::Mirror;
use crate::replica_store::Replica;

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
    pub mine: bool,
    pub origin: Option<BridgeOrigin>,
    pub before: Option<String>,
    pub block: Option<String>,
    pub agents: bool,
    pub to_review: bool,
    pub limit: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLastEdit {
    pub name: Option<String>,
    pub at: i64,
    pub actor: BridgeActor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRestoring {
    pub changes: Vec<BridgeObjectChange>,
    pub arranged: bool,
    pub mark: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRestored {
    pub left: Option<BridgeLeft>,
    pub asks: Option<BridgeRestoring>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChangePlace {
    pub page: Option<String>,
    pub block: Option<String>,
    pub row: Option<String>,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeTextSpan {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeObjectChange {
    pub kind: String,
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub values_before: Vec<BridgeTextSpan>,
    pub values_after: Vec<BridgeTextSpan>,
    pub place: BridgeChangePlace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProposedChanges {
    pub changes: Vec<BridgeObjectChange>,
    pub follows: Vec<BridgeResource>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSkippedStep {
    pub step: i64,
    pub what: String,
    pub reason: Vec<BridgeSaid>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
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
    pub turn: Option<BridgeEntryTurn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEntryTurn {
    pub id: String,
    pub thread: String,
    pub page: Option<String>,
    pub table: Option<String>,
    pub name: String,
    pub made: bool,
    pub changes: i64,
    pub pages: i64,
    pub tables: i64,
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

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHistory {
    pub entries: Vec<BridgeEntry>,
    pub more: bool,
}

#[frb(non_opaque)]
pub struct BridgeVersion {
    pub workspace: LiquidWorkspace,
    pub changes: Vec<BridgeObjectChange>,
    pub newest: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLeft {
    pub notices: Vec<String>,
    pub cells: u32,
    pub texts: u32,
    pub blocks: u32,
    pub hidden: u32,
    pub views: u32,
    pub app_views: u32,
    pub purged: u32,
    pub unnamed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePlace {
    pub at: BridgeResource,
    pub area: Option<String>,
    pub row: Option<String>,
    pub pages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRevised {
    pub left: BridgeLeft,
    pub places: Vec<BridgePlace>,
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
    pub went: Vec<BridgeWent>,
    pub stays: Vec<BridgeStays>,
    pub moved: Option<BridgeMovedSince>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStaysWhy {
    Changed,
    Rewritten,
    AddedTo,
    Moved,
    Filled,
    Purged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStays {
    pub what: String,
    pub why: BridgeStaysWhy,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReturned {
    pub action: String,
    pub left: BridgeLeft,
    pub went: Vec<BridgeWent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWent {
    pub title: String,
    pub words: Option<String>,
    pub by_others: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChangeLine {
    pub title: String,
    pub actions: Vec<String>,
    pub places: i64,
    pub lost: i64,
    pub by: Vec<BridgeActor>,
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
        let mut query = asked.to_core()?;
        let (listed, roles) = self.ask(|workspace| {
            if asked.mine {
                query.actor = Some(Actor::Person(workspace.owner().clone()));
            }
            Ok((workspace.entries_by_turn(&query)?, workspace.roles()?))
        })?;
        let entries = listed.entries.into_iter();
        Ok(BridgeHistory {
            entries: entries
                .map(|entry| BridgeEntry::of(entry, &roles))
                .collect(),
            more: listed.more,
        })
    }

    pub fn last_edit(&self, page: String) -> Result<Option<BridgeLastEdit>, String> {
        self.edit_for(page, false)
    }

    pub fn first_edit(&self, page: String) -> Result<Option<BridgeLastEdit>, String> {
        self.edit_for(page, true)
    }

    fn edit_for(&self, page: String, first: bool) -> Result<Option<BridgeLastEdit>, String> {
        let page = given(&page, "page")?;
        let last = self.ask(|workspace| workspace.page_edit_details(&page, first))?;
        Ok(last.map(|(at, actor, name)| BridgeLastEdit {
            name,
            at,
            actor: actor.mirror(),
        }))
    }

    pub fn revert(&self, actions: Vec<String>) -> Result<BridgeReverted, String> {
        let actions = each_given(&actions, "action")?;
        let mut answer = BridgeReverted {
            action: None,
            conflict: false,
            purged: false,
            later_action: None,
            later_title: None,
            page: None,
            left: None,
            went: Vec::new(),
            stays: Vec::new(),
            moved: None,
        };
        let done = self.history_step(RevertKind::Revert, &actions, |_, _| {});
        match done {
            Ok(applied) => {
                answer.left = Some(applied.left.mirror());
                answer.went = applied.went.mirror();
                answer.stays = applied.stays.mirror();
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
            Err(Error::NoChange) => return Err("nothing of it is left".into()),
            Err(error) => return Err(message(error)),
        }
        Ok(answer)
    }

    pub fn undone(&self, actions: Vec<String>) -> Result<Vec<String>, String> {
        let actions = each_given(&actions, "action")?;
        self.ask(|workspace| workspace.undone(&actions))
            .map(Mirror::mirror)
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

    pub(crate) fn history_step(
        &self,
        kind: RevertKind,
        ids: &[ActionId],
        mut show: impl FnMut(&mut Workspace<Replica>, &Applied),
    ) -> Result<Applied, Error> {
        let mut inner = self.writable()?;
        let owner = inner.owner();
        let chosen = inner.workspace.choose_revision(&owner, kind, ids)?;
        let large = if_large(chosen.writes);
        self.beside(inner, large, |workspace, owner| {
            let done = workspace.revise(owner, &chosen)?.ok_or(Error::NoChange)?;
            show(workspace, &done);
            Ok(done)
        })
    }

    pub fn undo(&self) -> Result<Option<BridgeRevised>, String> {
        self.revised(RevertKind::Undo)
    }

    pub fn redo(&self) -> Result<Option<BridgeRevised>, String> {
        self.revised(RevertKind::Redo)
    }

    fn revised(&self, kind: RevertKind) -> Result<Option<BridgeRevised>, String> {
        let mut places = Vec::new();
        let applied = match self.history_step(kind, &[], |w, a| {
            places = w.revised_places(&a.action).unwrap_or_default();
        }) {
            Ok(done) => done,
            Err(Error::NoChange) => return Ok(None),
            Err(error) => return Err(message(error)),
        };
        Ok(Some(BridgeRevised {
            left: applied.left.mirror(),
            places: places.mirror(),
        }))
    }

    pub fn restore(
        &self,
        page: String,
        to: String,
        fields: bool,
        told: Option<String>,
    ) -> Result<BridgeRestored, String> {
        let (page, to) = version_at(&page, &to)?;
        let mut asks = None;
        let applied = self.change_maybe(|workspace, owner| {
            let restored = workspace.restore_told(owner, (&page, &to), fields, told.as_deref())?;
            Ok(match restored {
                Restored::Applied(applied) => Some(*applied),
                Restored::Asks(now) => {
                    asks = Some(now);
                    None
                }
            })
        })?;
        Ok(BridgeRestored {
            left: applied
                .map(|applied| applied.left)
                .or_else(|| asks.as_mut()?.left.take())
                .mirror(),
            asks: asks.mirror(),
        })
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

    pub fn preview(
        &self,
        page: String,
        to: String,
        of: Option<Vec<String>>,
    ) -> Result<Option<BridgeVersion>, String> {
        let (page, to) = version_at(&page, &to)?;
        let of: Option<Vec<ActionId>> = of.map(|of| each_given(&of, "action")).transpose()?;
        let found = self.change_with(|workspace, _| {
            let read = match &of {
                Some(of) => workspace.version_documents(&page, &to, of),
                None => workspace.compared_documents(&page, &to),
            };
            let read = match read {
                Err(Error::NotFound) => return Ok((None, None)),
                read => read?,
            };
            let newest = workspace.is_newest(&page, &to)?;
            Ok((None, Some((read, newest, workspace.week_begins()))))
        })?;
        let Some(((documents, changes), newest, week_begins)) = found else {
            return Ok(None);
        };
        Ok(Some(BridgeVersion {
            workspace: LiquidWorkspace::version(documents, week_begins)?,
            changes: changes.mirror(),
            newest,
        }))
    }

    pub fn versions_since(&self, page: String) -> Result<Option<i64>, String> {
        let page = given(&page, "page")?;
        self.ask(|workspace| workspace.versions_since(&page))
    }
}

fn version_at(page: &String, to: &String) -> Result<(PageId, ActionId), String> {
    Ok((given(page, "page")?, given(to, "version")?))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BridgeTrashKind {
    Page,
    Template,
    Table,
    Source,
    App,
}

pub struct BridgeTrashItem {
    pub unreadable: bool,
    pub kind: BridgeTrashKind,
    pub id: String,
    pub name: String,
    pub icon: String,
    pub parent: Option<String>,
}

pub struct BridgeTrashed {
    pub restore_blocker: Option<String>,
    pub action: String,
    pub original: String,
    pub actor: BridgeActor,
    pub at: i64,
    pub review: bool,
    pub area: String,
    pub area_name: String,
    pub path: Vec<String>,
    pub fallback: bool,
    pub item: BridgeTrashItem,
    pub below: Vec<BridgeTrashItem>,
}

fn trash_item(item: liquid_core::TrashItem) -> BridgeTrashItem {
    use BridgeTrashKind as Kind;
    let (kind, id) = match item.target {
        Purge::Page(id) if item.template => (Kind::Template, id.to_string()),
        Purge::Page(id) => (Kind::Page, id.to_string()),
        Purge::Table(id) => (Kind::Table, id.to_string()),
        Purge::Source(id) => (Kind::Source, id.to_string()),
        Purge::App(id) => (Kind::App, id.to_string()),
    };
    BridgeTrashItem {
        unreadable: item.unreadable,
        kind,
        id,
        name: item.name,
        icon: item.icon,
        parent: item.parent.mirror(),
    }
}

impl LiquidWorkspace {
    pub fn trash(&self) -> Result<Vec<BridgeTrashed>, String> {
        Ok(self
            .ask(Workspace::trash)?
            .into_iter()
            .map(|entry| BridgeTrashed {
                restore_blocker: entry.restore_blocker().map(str::to_owned),
                action: entry.action.mirror(),
                original: entry.original.mirror(),
                actor: entry.actor.mirror(),
                at: entry.at,
                review: entry.review,
                area: entry.area.id.mirror(),
                area_name: entry.area.name,
                path: entry.path,
                fallback: entry.fallback,
                item: trash_item(entry.item),
                below: entry.below.into_iter().map(trash_item).collect(),
            })
            .collect())
    }

    pub fn restore_trash(&self, action: String) -> Result<BridgeReturned, String> {
        let id = given(&action, "action")?;
        self.change(|workspace, owner| workspace.restore_trash(owner, &id))
            .map(|done| BridgeReturned {
                action: done.action.mirror(),
                left: done.left.mirror(),
                went: done.went.mirror(),
            })
            .map_err(message)
    }

    pub fn purge_trash(&self, action: String) -> Result<Option<String>, String> {
        let id = given(&action, "action")?;
        self.change(|workspace, owner| workspace.purge_trash(owner, &id))
            .map_err(message)?;
        Ok(self.ask(Workspace::clear_log).err())
    }

    pub fn trash_table(&self, table: String, start: u32) -> Result<Vec<Vec<String>>, String> {
        let table = given(&table, "table")?;
        self.ask(|workspace| workspace.trash_table(&table, start as usize))
    }
}
