use std::ops::Range;

use liquid_core::{
    ActionId, Actor, BlockId, ChangeLine, ChangePlace, Document, Entry, EntryQuery, EntryTurn,
    Left, ObjectChange, Origin, Pending, Permission, ProposedChanges, Restoring, ReviewMarks,
    ReviewState, RevisedPlace, Role, RoleId, SkippedStep, Stays, StaysWhy, ThreadChanges, Went,
};
use meta_harness_core::visible_name;

use super::{Mirror, mirrors};
use crate::api::history::{
    BridgeActor, BridgeActorHost, BridgeActorKind, BridgeChangeLine, BridgeChangePlace,
    BridgeEntry, BridgeEntryQuery, BridgeEntryTurn, BridgeLeft, BridgeObjectChange, BridgeOrigin,
    BridgePending, BridgePlace, BridgeProposedChanges, BridgeRestoring, BridgeReviewMark,
    BridgeReviewMarkKind, BridgeReviewMarks, BridgeSkippedStep, BridgeStays, BridgeStaysWhy,
    BridgeTextSpan, BridgeThreadChanges, BridgeWent,
};
use crate::api::workspace::BridgeResource;
use crate::given::given;

mirrors! {
    (place: RevisedPlace) -> BridgePlace { at: BridgeResource::of(&place.at), area,
        row, pages }
    (change: ObjectChange) -> BridgeObjectChange {
        values_before: spans(change.values_before),
        values_after: spans(change.values_after),
        kind,
        name,
        before,
        after,
        place,
    }
    (place: ChangePlace) -> BridgeChangePlace { page, block, row, field }
    (told: Restoring) -> BridgeRestoring { changes, arranged, mark }
    (proposed: ProposedChanges) -> BridgeProposedChanges {
        follows: proposed.follows.iter().map(BridgeResource::of).collect(),
        changes,
    }
    (pending: Pending) -> BridgePending { action, at, actor, title, pages, tables }
    (step: SkippedStep) -> BridgeSkippedStep { step, what, reason }
    (went: Went) -> BridgeWent { title, words, by_others }
    (stays: Stays) -> BridgeStays { what, why, count }
    (line: ChangeLine) -> BridgeChangeLine { title, actions, places, lost, by }
    (thread: ThreadChanges) -> BridgeThreadChanges { actor, at, lines, elsewhere }
    (found: ReviewMarks) -> BridgeReviewMarks {
        marks: found
            .blocks
            .into_iter()
            .map(|(block, action)| mark(BridgeReviewMarkKind::Block, action, block))
            .chain(found.rows.into_iter().map(|(block, row, action)| BridgeReviewMark {
                row: Some(row.mirror()),
                ..mark(BridgeReviewMarkKind::Row, action, block)
            }))
            .chain(found.cells.into_iter().map(|(block, row, field, action)| BridgeReviewMark {
                row: Some(row.mirror()),
                field: Some(field.mirror()),
                ..mark(BridgeReviewMarkKind::Cell, action, block)
            }))
            .chain(
                found
                    .removed
                    .into_iter()
                    .map(|(block, action)| mark(BridgeReviewMarkKind::Removed, action, block)),
            )
            .chain(found.fields.into_iter().map(|field| {
                let kind = match field.option {
                    Some(_) => BridgeReviewMarkKind::Option,
                    None => BridgeReviewMarkKind::Field,
                };
                BridgeReviewMark {
                    field: Some(field.field.mirror()),
                    option: field.option.mirror(),
                    added: field.added,
                    renamed_from: field.renamed_from,
                    ..mark(kind, field.action, field.table)
                }
            }))
            .collect(),
        created,
    }
}

fn spans(values: Vec<Range<usize>>) -> Vec<BridgeTextSpan> {
    let unit = |at| i64::try_from(at).unwrap_or(i64::MAX);
    let spans = values.into_iter().map(|at| BridgeTextSpan {
        start: unit(at.start),
        end: unit(at.end),
    });
    spans.collect()
}

fn mark(kind: BridgeReviewMarkKind, action: ActionId, block: BlockId) -> BridgeReviewMark {
    BridgeReviewMark {
        kind,
        action: action.mirror(),
        block: block.mirror(),
        row: None,
        field: None,
        option: None,
        added: false,
        renamed_from: None,
    }
}

impl Mirror<BridgeLeft> for Left {
    fn mirror(self) -> BridgeLeft {
        let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
        BridgeLeft {
            notices: self.notices,
            cells: count(self.cells),
            texts: count(self.texts),
            blocks: count(self.blocks),
            hidden: count(self.hidden),
            views: count(self.views),
            app_views: count(self.app_views),
            purged: count(self.purged),
            unnamed: self.unnamed,
        }
    }
}

impl Mirror<BridgeActor> for Actor {
    fn mirror(self) -> BridgeActor {
        let mut on = None;
        let (kind, id, person) = match self {
            Self::Person(person) => (BridgeActorKind::Person, person.mirror(), None),
            Self::Automation(automation) => {
                (BridgeActorKind::Automation, automation.mirror(), None)
            }
            Self::Agent {
                profile,
                for_person,
                host,
                host_name,
                ..
            } => {
                on = (!host.is_empty()).then(|| BridgeActorHost {
                    id: host,
                    name: visible_name(&host_name),
                });
                (
                    BridgeActorKind::Agent,
                    profile.mirror(),
                    Some(for_person.mirror()),
                )
            }
            Self::App { caller, .. } => return caller.mirror(),
        };
        BridgeActor {
            kind,
            id,
            person,
            host: on,
        }
    }
}

impl Mirror<BridgeOrigin> for Origin {
    fn mirror(self) -> BridgeOrigin {
        match self {
            Self::Ui => BridgeOrigin::App,
            Self::Api => BridgeOrigin::Api,
            Self::Automation => BridgeOrigin::Automation,
            Self::Cli => BridgeOrigin::Cli,
        }
    }
}

impl Mirror<BridgeStaysWhy> for StaysWhy {
    fn mirror(self) -> BridgeStaysWhy {
        match self {
            Self::Changed => BridgeStaysWhy::Changed,
            Self::Rewritten => BridgeStaysWhy::Rewritten,
            Self::AddedTo => BridgeStaysWhy::AddedTo,
            Self::Moved => BridgeStaysWhy::Moved,
            Self::Filled => BridgeStaysWhy::Filled,
            Self::Purged => BridgeStaysWhy::Purged,
        }
    }
}

impl Mirror<Origin> for BridgeOrigin {
    fn mirror(self) -> Origin {
        match self {
            Self::App => Origin::Ui,
            Self::Api => Origin::Api,
            Self::Automation => Origin::Automation,
            Self::Cli => Origin::Cli,
        }
    }
}

impl BridgeEntryQuery {
    pub(crate) fn to_core(&self) -> Result<EntryQuery, String> {
        let automation = given::<Option<_>>(&self.automation, "automation")?;
        Ok(EntryQuery {
            page: given(&self.page, "page")?,
            actor: automation.map(Actor::Automation),
            origin: self.origin.mirror(),
            before: given(&self.before, "before")?,
            block: given(&self.block, "block")?,
            agents: self.agents,
            to_review: self.to_review,
            limit: usize::try_from(self.limit.clamp(1, 500)).unwrap_or(1),
        })
    }
}

fn role_name(roles: &[Role], role: &RoleId) -> String {
    roles
        .iter()
        .find(|kept| kept.id == *role)
        .map_or_else(|| "a deleted Role".into(), |kept| kept.setup.name.clone())
}

fn thread_of(actor: &Actor) -> String {
    match actor {
        Actor::Agent { thread, .. } => thread.clone(),
        Actor::App { caller, .. } => thread_of(caller),
        Actor::Person(_) | Actor::Automation(_) => String::new(),
    }
}

impl BridgeEntryTurn {
    fn of(turn: EntryTurn, thread: String) -> Self {
        let (page, table) = match turn.place.at {
            Document::Page(page) => (Some(page.mirror()), None),
            Document::Table(table) => (None, Some(table.mirror())),
            _ => (None, None),
        };
        Self {
            id: turn.id.mirror(),
            thread,
            page,
            table,
            name: turn.place.name,
            made: turn.place.made,
            changes: turn.changes.mirror(),
            pages: turn.pages.mirror(),
            tables: turn.tables.mirror(),
        }
    }
}

impl BridgeEntry {
    pub(crate) fn of(entry: Entry, roles: &[Role]) -> Self {
        let thread = thread_of(&entry.actor);
        Self {
            actions: entry.actions.mirror(),
            cursor: entry.cursor.mirror(),
            at: entry.at,
            actor: entry.actor.mirror(),
            approver: entry.approver.mirror(),
            quiet: entry.quiet,
            origin: entry.origin.mirror(),
            allowed_by: match &entry.permission {
                Permission::Owner => "Can manage".into(),
                Permission::Role(role) => role_name(roles, role),
                Permission::Agent {
                    role, grant_role, ..
                } => format!(
                    "{} and {}",
                    role_name(roles, role),
                    role_name(roles, grant_role)
                ),
            },
            title: entry.title,
            page: entry.page.mirror(),
            undone: entry.undone,
            revertable: entry.revertable,
            purged: entry.purged,
            deleted_table: entry.deleted_table.mirror(),
            deleted_page: entry.deleted_page.mirror(),
            deleted_source: entry.deleted_source.mirror(),
            to_review: entry.review == Some(ReviewState::ToReview),
            kept_by: match entry.review {
                Some(ReviewState::Kept(actor)) => Some(actor.mirror()),
                _ => None,
            },
            skipped: entry.skipped.mirror(),
            stopped: entry.stopped,
            turn: entry.turn.map(|turn| BridgeEntryTurn::of(turn, thread)),
        }
    }
}
