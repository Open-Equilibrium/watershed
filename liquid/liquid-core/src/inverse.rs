use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue};

use crate::ai_mark::{beside_cell, is_open_mark};
use crate::calculation::LINES;
use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_cells::{Plan, Undone};
use crate::inverse_moment::Moment;
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::inverse_shown::{Chosen, hidden};
use crate::inverse_staying::{Others, Staying, cut_again};
use crate::patch::{self, Holders, object};
use crate::review_stand::Order;
use crate::source::SOURCES;
use crate::{
    BlockId, CopiedRun, Document, Error, RowId, automation, connection, database, link_index,
    model, numbering, role, row_move, section_value, values,
};
use crate::{app_draft, conversation, drawing, outside_row, root_map, tab};

pub(crate) type Settled<T> = Result<Result<T, Open>, Error>;

pub(crate) type Gone = HashSet<(&'static str, String)>;

fn stays(document: &Document, gone: &Gone, path: &[Step], key: &str) -> bool {
    let keys: Vec<&str> = path
        .iter()
        .map_while(|step| match step {
            Step::Key(key) => Some(key.as_str()),
            Step::Item(..) => None,
        })
        .collect();
    let top = keys.first().copied().unwrap_or(key);
    if patch::is_mark_key(key)
        || connection::is_link(document, &keys, key)
        || *document == Document::Workspace
            && [section_value::REGISTRY, link_index::LINKS].contains(&top)
    {
        return true;
    }
    if *document == Document::Workspace && numbering::is_carried(key) {
        return true;
    }
    if matches!(document, Document::Table(_)) && top != model::VIEWS {
        let row = match &keys[..] {
            [_, _, map, row, ..] if *map == database::ROWS => Some((*row).to_owned()),
            [_, _, map] if *map == database::ROWS => Some(key.to_owned()),
            [_, _] => row_move::moved_row(key).map(|row| row.to_string()),
            _ => None,
        };
        return row.is_some_and(|row| gone.contains(&(database::ROWS, row)));
    }
    let entry = keys.get(1).copied().unwrap_or(key);
    let returns = top == SOURCES && key == model::DELETED;
    let lost = |(map, id): &(&str, String)| *map == top && id == entry;
    !keys.is_empty() && !returns && gone.iter().any(lost)
}

#[derive(Clone, PartialEq)]
pub(crate) enum Step {
    Key(String),
    Item(ObjId, ObjId),
}

#[derive(Clone, Default)]
pub(crate) struct Touched {
    pub(crate) path: Vec<Step>,
    pub(crate) made: bool,
    items: bool,
    pub(crate) keys: BTreeSet<String>,
}

pub(crate) fn held(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
    let found = match heads {
        Some(heads) => doc.get_at(map, key, heads),
        None => doc.get(map, key),
    };
    let (value, id) = found.ok().flatten()?;
    Some(Held::read(value, id))
}

pub(crate) fn by_key(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<ObjId> {
    match held(doc, map, key, heads)? {
        Held::Object(_, id) => Some(id),
        Held::Scalar(_) => None,
    }
}

fn by_keys(doc: &AutoCommit, path: &[Step], heads: Heads) -> Option<ObjId> {
    Moment::of(doc, heads).at(path)
}

pub(crate) fn align(
    doc: &AutoCommit,
    path: &[Step],
    sequence: &ObjId,
    (before, after): (&[ChangeHash], &[ChangeHash]),
    copies: &Copies,
) -> Result<Aligned, Error> {
    let then = |heads: &[ChangeHash]| {
        if by_keys(doc, path, Some(heads)).as_ref() == Some(sequence) {
            Units::read(doc, sequence, Some(heads))
        } else {
            Ok(Units::default())
        }
    };
    let found = by_keys(doc, path, None);
    let same = found.as_ref().map(|here| copies.same(doc, here, sequence));
    let (same, open) = match same.transpose() {
        Ok(same) => (same == Some(true), None),
        Err(open) => (false, Some(open)),
    };
    let here = found.filter(|_| same);
    let now = match &here {
        Some(here) => Units::read(doc, here, None)?,
        None => Units::default(),
    };
    let (was, made) = (then(before)?, then(after)?);
    let mut kept = places(&was.items, &made.items);
    let unpaired = pair_copies(
        doc,
        (&was.items, before),
        (&made.items, after),
        &mut kept,
        copies,
    )?;
    Ok(Aligned::new(
        doc,
        (was, made),
        (kept, open.or(unpaired)),
        (here, now),
        copies,
    ))
}

pub(crate) fn touched(doc: &AutoCommit, changes: &[Change]) -> BTreeMap<ObjId, Touched> {
    let mut all: BTreeMap<ObjId, Touched> = BTreeMap::new();
    let mut holders = Holders::default();
    for change in changes {
        for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
            let container = object(&operation.obj);
            let entry = all
                .entry(container.clone())
                .or_insert_with_key(|container| {
                    let holders = holders.path(doc, container);
                    let held = holders.iter().skip(1).map(|(object, _)| object);
                    let steps = holders.iter().zip(held.chain([container]));
                    let step = |((holder, prop), held): (&(ObjId, Prop), &ObjId)| match prop {
                        Prop::Map(key) => Step::Key(key.clone()),
                        Prop::Seq(_) => Step::Item(holder.clone(), held.clone()),
                    };
                    Touched {
                        path: steps.map(step).collect(),
                        ..Touched::default()
                    }
                });
            let made = ObjId::Id(id, change.actor_id().clone(), 0);
            let step = match operation.key {
                Key::Map(key) => {
                    entry.keys.insert(key.to_string());
                    Step::Key(key.to_string())
                }
                Key::Seq(_) => {
                    entry.items = true;
                    Step::Item(container, made.clone())
                }
            };
            if matches!(operation.action, OpType::Make(_)) {
                let mut path = entry.path.clone();
                path.push(step);
                let made = all.entry(object(&ObjectId::Id(OpId(id, change.actor_id().clone()))));
                made.or_default().path = path;
            }
        }
    }
    let ranges: Vec<_> = changes
        .iter()
        .map(|change| (change.actor_id(), change.start_op().get()..=change.max_op()))
        .collect();
    for (id, touched) in &mut all {
        touched.made = matches!(id, ObjId::Id(counter, actor, _) if ranges
            .iter()
            .any(|(by, made)| *by == actor && made.contains(counter)));
    }
    all
}

fn entries_in(touched: &BTreeMap<ObjId, Touched>) -> BTreeSet<(String, String)> {
    let mut entries = BTreeSet::new();
    for found in touched.values() {
        let mut path = entry_of(&found.path).into_iter();
        match (path.next(), path.next()) {
            (Some(map), Some(id)) => {
                entries.insert((map, id));
            }
            (Some(map), None) => {
                entries.extend(found.keys.iter().map(|id| (map.clone(), id.clone())));
            }
            _ => {}
        }
    }
    entries
}

struct Together<'a> {
    changes: &'a [Change],
    before: Vec<ChangeHash>,
    after: Vec<ChangeHash>,
}

fn runs<'a>(doc: &mut AutoCommit, changes: &'a [Change]) -> Vec<Together<'a>> {
    let mut order: Option<Order> = None;
    let mut runs: Vec<Together> = Vec::new();
    let mut members: HashSet<ChangeHash> = HashSet::new();
    let mut first: Vec<ChangeHash> = Vec::new();
    for (at, change) in changes.iter().enumerate() {
        let deps = change.deps();
        let mut begins = runs.is_empty();
        for dep in deps.iter().filter(|_| at > 0) {
            let known = runs.last().is_some_and(|run| run.before.contains(dep));
            if !known && !members.contains(dep) {
                let order = order.get_or_insert_with(|| Order::of(doc, changes[0].deps()));
                begins |= first.iter().any(|member| order.saw(dep, member));
            }
        }
        if begins {
            let mut unseen = runs.last().map_or_else(Vec::new, |run| run.after.clone());
            if let Some(order) = &order {
                unseen.retain(|head| !deps.iter().any(|dep| dep == head || order.saw(dep, head)));
            }
            members.clear();
            first.clear();
            runs.push(Together {
                changes: &changes[at..at],
                before: unseen.clone(),
                after: unseen,
            });
        }
        if let Some(run) = runs.last_mut() {
            run.changes = &changes[at - run.changes.len()..=at];
            for dep in deps {
                if !members.contains(dep) && !run.before.contains(dep) {
                    run.before.push(*dep);
                }
            }
            run.after.retain(|head| !deps.contains(head));
            run.after.push(change.hash());
        }
        if !deps.iter().any(|dep| members.contains(dep)) {
            first.push(change.hash());
        }
        members.insert(change.hash());
    }
    runs
}

fn begins(run: &[Change]) -> bool {
    run[0].deps().iter().all(root_map::is_fixed)
}

#[derive(Default)]
pub(crate) struct Taken {
    pub(crate) automations: BTreeSet<crate::AutomationId>,
    pub(crate) edited: Vec<(BlockId, RowId)>,
    pub(crate) copied: Vec<CopiedRun>,
    pub(crate) changed: bool,
    pub(crate) noted: Vec<Document>,
    pub(crate) roles_stay: bool,
    pub(crate) lifts: bool,
    pub(crate) left: crate::Left,
    pub(crate) kept: Vec<Kept>,
}

pub(crate) struct Kept {
    pub(crate) document: Document,
    pub(crate) cells: Vec<(String, String)>,
    pub(crate) texts: usize,
    pub(crate) blocks: usize,
}

impl Taken {
    pub(crate) fn unwritten(&self) -> Error {
        if self.left != crate::Left::default() {
            Error::Conflict
        } else {
            Error::NoChange
        }
    }
}

pub(crate) fn take_back(
    doc: &mut AutoCommit,
    (document, gone): (&Document, &Gone),
    (changes, again): (&[Change], &[Change]),
    (others, copies, undone): (&Others, &Copies, &Undone),
    ends: bool,
) -> Settled<Taken> {
    let mut changes = changes.to_vec();
    changes.sort_by(|one, other| {
        let of = |change: &Change| (change.start_op(), change.actor_id().clone());
        of(one).cmp(&of(other))
    });
    let plan = match Plan::of(doc, gone, &changes, undone)? {
        Ok(plan) => plan,
        Err(open) => return Ok(Err(open)),
    };
    let start = doc.get_heads();
    let mut taken = Taken::default();
    let mut left = Left {
        runs: undone.runs.clone(),
        redirects: undone
            .redirects
            .iter()
            .filter_map(|(by, original)| {
                let change = doc.get_change_meta_by_hash(original)?;
                Some((*by, change.deps.to_vec()))
            })
            .collect(),
        ends,
        cells: plan.refused.iter().cloned().collect(),
        ..Left::default()
    };
    let mut entries: BTreeSet<Vec<String>> = BTreeSet::new();
    let chosen = Chosen::of(&changes, Some(start.clone()));
    let runs = runs(doc, &changes);
    for run in runs.iter().rev().filter(|run| !begins(run.changes)) {
        let heads = (run.before.clone(), run.after.clone());
        let inverse = if taken.copied.is_empty() {
            Inverse::of(
                doc,
                (document, gone),
                (&chosen, run.changes),
                heads,
                (others, copies, &plan),
                &mut left,
            )?
        } else {
            let mut copies = copies.clone();
            taken.copied.iter().for_each(|run| copies.follow_newer(run));
            Inverse::of(
                doc,
                (document, gone),
                (&chosen, run.changes),
                heads,
                (others, &copies, &plan),
                &mut left,
            )?
        };
        let inverse = match inverse {
            Ok(inverse) => inverse,
            Err(open) => return Ok(Err(open)),
        };
        entries.extend(inverse.entries.iter().cloned());
        taken.left.texts += inverse.texts;
        taken.left.blocks += inverse.blocks;
        taken
            .copied
            .extend(inverse.write(doc, gone)?.noted(document));
    }
    for again in again.iter().rev() {
        let mut copies = copies.clone();
        taken.copied.iter().for_each(|run| copies.follow_newer(run));
        let made = match cut_again(doc, &changes, again, &copies)? {
            Ok(made) => made,
            Err(open) => return Ok(Err(open)),
        };
        taken.copied.extend(made.noted(document));
    }
    taken.changed = runs.len() == 1 && doc.pending_ops() > 0;
    for entry in entries.iter().filter(|_| runs.len() > 1) {
        let (was, now) = (
            entry_at(doc, entry, Some(&start)),
            entry_at(doc, entry, None),
        );
        taken.changed =
            taken.changed || !alike(doc, (was.as_ref(), Some(&start)), (now.as_ref(), None))?;
    }
    for path in &entries {
        if let [map, id, rest @ ..] = &path[..]
            && map == automation::AUTOMATIONS
            && rest.first().is_none_or(|key| key != automation::LAST)
        {
            taken.automations.insert(crate::AutomationId::stored(id));
        }
    }
    if let Document::Table(table) = document
        && !plan.filled.is_empty()
        && let Some(known) = database::read(doc, table)?
    {
        for place @ (row, field) in &plan.filled {
            let visible = known
                .field(&crate::FieldId::stored(field))
                .ok()
                .and_then(|field| database::any_cell(doc, table, &RowId::stored(row), field));
            if visible.is_none() {
                left.cells.remove(place);
            }
        }
    }
    let shown = left.cells.iter().filter(|(_, shown)| **shown);
    let cells: BTreeSet<_> = shown
        .map(|((row, field), _)| (row, values::field_of(field)))
        .collect();
    taken.left.cells = cells.len();
    if cells.len() + taken.left.texts + taken.left.blocks > 0 {
        let cells = cells.into_iter();
        taken.kept.push(Kept {
            document: document.clone(),
            cells: cells
                .map(|(at, key)| (at.clone(), key.to_owned()))
                .collect(),
            texts: taken.left.texts,
            blocks: taken.left.blocks,
        });
    }
    (taken.roles_stay, taken.lifts) = (left.roles_stay, left.lifts);
    taken
        .left
        .notices
        .extend(left.notices.into_iter().map(String::from));
    taken
        .noted
        .extend((plan.recorded || left.last_run).then(|| document.clone()));
    taken.edited = edited(document, &plan);
    let (pending, mut copies) = (doc.pending_ops(), Made::default());
    plan.write(doc, &mut copies)?;
    taken.copied.extend(copies.noted(document));
    taken.changed |= doc.pending_ops() > pending;
    Ok(Ok(taken))
}

fn entry_at(doc: &AutoCommit, entry: &[String], heads: Heads) -> Option<Held> {
    let (key, path) = entry.split_last()?;
    let path: Vec<Step> = path.iter().cloned().map(Step::Key).collect();
    let then = Moment::of(doc, heads);
    let map = then.at(&path)?;
    then.held(&map, key)
}

fn entry_of(path: &[Step]) -> Vec<String> {
    path.iter()
        .map_while(|step| match step {
            Step::Key(key) => Some(key.clone()),
            Step::Item(..) => None,
        })
        .collect()
}

fn edited(document: &Document, plan: &Plan) -> Vec<(BlockId, RowId)> {
    let Document::Table(table) = document else {
        return Vec::new();
    };
    let rows = plan.edited.iter();
    rows.map(|row| (table.clone(), row.clone())).collect()
}

pub(crate) type Restored = (Vec<CopiedRun>, Vec<(BlockId, RowId)>);

pub(crate) fn restore(
    doc: &mut AutoCommit,
    (document, gone): (&Document, &Gone),
    then: Vec<ChangeHash>,
) -> Result<Restored, Error> {
    let mut since = doc.get_changes(&then);
    since.retain(|change| !root_map::is_fixed(&change.hash()));
    let heads = (then.clone(), doc.get_heads());
    let chosen = Chosen::of(&since, None);
    let plan = Plan::restoring(doc, gone, &since, &then);
    let inverse = Inverse::of(
        doc,
        (document, gone),
        (&chosen, &since),
        heads,
        (&Others::default(), &Copies::none(), &plan),
        &mut Left::default(),
    )?;
    let made = inverse.ok().map(|mut inverse| {
        inverse.maps.retain(|(map, key, was, _)| {
            let is_mark = beside_cell(key).is_some() && was.is_none();
            !is_mark || !is_open_or_empty(key, held(doc, map, key, None).as_ref())
        });
        let edited = edited(document, &plan);
        let mut copies = inverse.write(doc, gone)?;
        plan.write(doc, &mut copies)?;
        Ok::<_, Error>((copies.noted(document), edited))
    });
    Ok(made.transpose()?.unwrap_or_default())
}

pub(crate) type Cell = (String, String);

#[derive(Default)]
struct Left {
    redirects: HashMap<ChangeHash, Vec<ChangeHash>>,
    ends: bool,
    notices: BTreeSet<&'static str>,
    roles_stay: bool,
    runs: HashSet<crate::ActionId>,
    last_run: bool,
    lifts: bool,
    cells: BTreeMap<Cell, bool>,
    shown_again: HashSet<(ObjId, String)>,
}

impl Left {
    fn prior(&self, then: &Moment, map: &ObjId, path: &[Step], key: &str) -> Option<Held> {
        let tab = matches!(path, [_, _, Step::Key(tabs), _] if tabs == tab::TABS);
        if self.redirects.is_empty()
            || !(tab || matches!(key, crate::chart::SETUP | automation::SETUP))
        {
            return then.held(map, key);
        }
        let doc = then.doc;
        let mut stored = then.standing(map, key);
        while let [(_, id)] = stored.as_slice()
            && let Some(by) = doc.hash_for_opid(id)
            && let Some(before) = self.redirects.get(&by)
        {
            stored = Moment::of(doc, Some(before)).standing(map, key);
        }
        stored.pop().map(|(value, _)| value)
    }

    fn writes_on(&self, row: &[Step]) -> bool {
        let [
            Step::Key(blocks),
            Step::Key(_),
            Step::Key(rows),
            Step::Key(row),
        ] = row
        else {
            return false;
        };
        blocks == model::BLOCKS
            && rows == database::ROWS
            && self.cells.keys().any(|(at, _)| at == row)
    }
}

fn keeps_mark([was, made, now]: [&Option<Held>; 3], writes: bool) -> bool {
    let state = |held: &Option<Held>| match held {
        Some(Held::Scalar(value)) => outside_row::state_in(value.as_str()?),
        _ => None,
    };
    let (Some(made_as), Some(_)) = (state(made), state(now)) else {
        return false;
    };
    match state(was) {
        None => writes || now != made,
        Some(was) => was == made_as && now != made,
    }
}

pub(crate) fn cell(path: &[Step], key: &str) -> Option<Cell> {
    let (field, row) = match path {
        [row @ .., Step::Key(cells)] if row.len() == 4 && cells == database::CELLS => (key, row),
        row => (beside_cell(key)?, row),
    };
    let [
        Step::Key(blocks),
        Step::Key(_),
        Step::Key(rows),
        Step::Key(row),
    ] = row
    else {
        return None;
    };
    (blocks == model::BLOCKS && rows == database::ROWS).then(|| (row.clone(), field.to_owned()))
}

pub(crate) fn is_open(key: &str, held: &Held) -> bool {
    matches!(held, Held::Scalar(value) if value.as_str().is_some_and(|mark| is_open_mark(key, mark)))
}

fn is_open_or_empty(key: &str, held: Option<&Held>) -> bool {
    held.is_none_or(|held| is_open(key, held))
}

fn is_draft(path: &[Step]) -> bool {
    matches!(path, [Step::Key(map)] if map == app_draft::DRAFTS)
}

const ROLES_STAY: &str = "Later Role settings stay.";

fn setting(path: &[Step], key: &str) -> Option<(&'static str, &'static [&'static str])> {
    use crate::{capability_set, chart, source_tab};
    let (notice, related): (_, &[_]) = match path {
        [Step::Key(map), _] if map == role::ROLES && key == model::NAME => {
            return Some((ROLES_STAY, &[]));
        }
        [Step::Key(map), _] if map == role::ROLES => (ROLES_STAY, &[role::GRANTS, role::SENSITIVE]),
        [Step::Key(map), _] if map == automation::AUTOMATIONS => (
            "Later Automation settings stay.",
            &[
                automation::SETUP,
                automation::ROLE,
                automation::ON,
                automation::ATTENTION,
            ],
        ),
        [Step::Key(map), _] if map == model::BLOCKS && key == chart::SETUP => {
            return Some(("Later Chart settings stay.", &[]));
        }
        [Step::Key(map), _] if map == source_tab::TABS && key == source_tab::SETUP => {
            return Some(("Later Source filters stay.", &[]));
        }
        [Step::Key(map), _, Step::Key(tabs), _]
            if matches!(map.as_str(), model::BLOCKS | model::VIEWS)
                && tabs == tab::TABS
                && (key == model::ROW_FILTER || key.starts_with(tab::LIMIT)) =>
        {
            return Some(("Later View settings stay.", &[]));
        }
        [Step::Key(map), ..]
            if map == model::VIEWS
                && matches!(
                    key,
                    model::ROW_FILTER | model::ROW_SORT | tab::CARDS | tab::TOTALS
                ) =>
        {
            return Some(("Later View settings stay.", &[]));
        }
        [] if key == capability_set::DEFAULT_SET => {
            return Some(("The newer default capability set stays.", &[]));
        }
        _ => return None,
    };
    related.contains(&key).then_some((notice, related))
}

fn is_last_run(path: &[Step], key: &str) -> bool {
    let [Step::Key(map), Step::Key(_)] = path else {
        return false;
    };
    map == automation::AUTOMATIONS && key == automation::LAST
}

fn always_there(map: &ObjId, key: &str) -> bool {
    if *map == ROOT {
        root_map::is_name(key)
    } else {
        [drawing::ELEMENTS, conversation::SEEN, tab::TABS].contains(&key)
    }
}

pub(crate) const HIDDEN: Held = Held::Scalar(ScalarValue::Boolean(true));

fn returned(doc: &AutoCommit, (was, here): (&ObjId, &ObjId), before: &[ChangeHash]) -> bool {
    held(doc, was, model::DELETED, Some(before)) == Some(HIDDEN)
        && held(doc, here, model::DELETED, None) == Some(Held::Scalar(ScalarValue::Boolean(false)))
}

struct Inverse {
    entries: BTreeSet<Vec<String>>,
    texts: usize,
    blocks: usize,
    maps: Vec<(ObjId, String, Option<Held>, bool)>,
    start: Vec<ChangeHash>,
    sequences: Vec<(ObjId, Rewrite)>,
    before: Vec<ChangeHash>,
    after: Vec<ChangeHash>,
}

impl Inverse {
    fn of(
        doc: &AutoCommit,
        (document, gone): (&Document, &Gone),
        (chosen, changes): (&Chosen, &[Change]),
        (before, after): (Vec<ChangeHash>, Vec<ChangeHash>),
        (others, copies, plan): (&Others, &Copies, &Plan),
        left: &mut Left,
    ) -> Settled<Self> {
        let mut touched = touched(doc, changes);
        let [then, since, current] = &[
            Moment::before(doc, &before, chosen),
            Moment::of(doc, Some(&after)),
            Moment::of(doc, None),
        ];
        let staying = Staying::of(
            doc,
            document,
            &entries_in(&touched),
            (&before, &after),
            (others, copies),
        )?;
        let staying = match staying {
            Ok(staying) => staying,
            Err(open) => return Ok(Err(open)),
        };
        touched.retain(|_, found| {
            found.keys.retain(|key| {
                !stays(document, gone, &found.path, key) && !plan.handles(&found.path, key)
            });
            let path = entry_of(&found.path);
            if let [map, rest @ ..] = &path[..] {
                match rest {
                    [] => found.keys.retain(|id| !staying.holds(map, id)),
                    [id, ..] if staying.holds(map, id) => return false,
                    _ => {}
                }
            }
            !found.keys.is_empty() || found.items && !stays(document, gone, &found.path, "")
        });
        let mut aligned: HashMap<&ObjId, Aligned> = HashMap::new();
        for (id, found) in &touched {
            let mut sequences = Vec::new();
            if found.items && !found.made {
                sequences.push((&found.path[..], id));
            }
            for (at, step) in found.path.iter().enumerate() {
                if let Step::Item(sequence, _) = step {
                    sequences.push((&found.path[..at], sequence));
                }
            }
            for (path, sequence) in sequences {
                if !aligned.contains_key(sequence) {
                    let found = align(doc, path, sequence, (&before, &after), copies)?;
                    aligned.insert(sequence, found);
                }
            }
        }
        if let Some(open) = aligned.values_mut().find_map(|aligned| aligned.open.take()) {
            return Ok(Err(open));
        }
        let idle = idle(&touched, [then, since, current], &aligned)?;
        let blocks = staying.blocks();
        let mut entries = staying.paths();
        let maps = staying.maps.into_iter();
        let mut maps: Vec<_> = maps
            .map(|(map, key, value)| (map, key, value, false))
            .collect();
        let mut kept: Vec<Vec<String>> = Vec::new();
        for (id, found) in touched.iter().filter(|(_, found)| !found.keys.is_empty()) {
            if idle.iter().any(|path| found.path.starts_with(path)) {
                continue;
            }
            if since.walk(&found.path, &aligned).as_ref() != Some(id) {
                continue;
            }
            let Some(here) = current.walk(&found.path, &aligned) else {
                continue;
            };
            match copies.same(doc, &here, id) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(open) => return Ok(Err(open)),
            }
            if found.made && (placed(doc, document, &found.path) || concealed(current, &found.path))
            {
                continue;
            }
            if sets_removed_line(doc, found, &here) {
                continue;
            }
            for key in &found.keys {
                if idle.contains(&under(&found.path, key)) {
                    continue;
                }
                if key == crate::comment::RESOLVED
                    && since.held(id, key).is_none()
                    && let [Step::Key(map), Step::Key(top)] = found.path.as_slice()
                    && map == crate::comment::COMMENTS
                    && crate::comment::later_reply(doc, top, &after)
                {
                    continue;
                }
                let made = since.held(id, key);
                let was = (!found.made)
                    .then(|| left.prior(then, id, &found.path, key))
                    .flatten();
                let was = was.filter(|was| !is_open(key, was));
                let hidden = hidden(then, chosen, (id, &here), key);
                let hidden = hidden.filter(|hidden| !is_open(key, hidden));
                if !found.made && was == made && hidden.is_none() {
                    continue;
                }
                if key == model::LOST && was.is_none() && returned(doc, (id, &here), &before) {
                    entries.insert(entry_of(&under(&found.path, model::DELETED)));
                    maps.push((here.clone(), model::DELETED.to_owned(), Some(HIDDEN), false));
                    continue;
                }
                if key == model::DELETED
                    && was == Some(HIDDEN)
                    && held(doc, id, model::LOST, Some(&before)).is_none()
                    && model::is_lost(doc, &here)
                {
                    entries.insert(entry_of(&under(&found.path, model::LOST)));
                    maps.push((here.clone(), model::LOST.to_owned(), None, false));
                    continue;
                }
                let now = current.held(&here, key);
                let switches_off = key == automation::ON && was != Some(HIDDEN);
                if !found.made
                    && let Some((notice, related)) = setting(&found.path, key)
                    && (made != now
                        || !switches_off
                            && related
                                .iter()
                                .any(|other| since.held(id, other) != current.held(&here, other)))
                {
                    left.roles_stay |= notice == ROLES_STAY && key != model::NAME;
                    if was != now {
                        left.notices.insert(notice);
                    }
                    continue;
                }
                if !found.made
                    && database::is_origin(key)
                    && keeps_mark([&was, &made, &now], left.writes_on(&found.path))
                {
                    continue;
                }
                let hides = |obj, heads| held(doc, obj, model::DELETED, heads) == Some(HIDDEN);
                let ended = key == model::LOST && was.is_some() && now.is_none();
                if ended && hides(id, Some(&after[..])) != hides(&here, None) {
                    continue;
                }
                let lost = |obj, heads| held(doc, obj, model::LOST, heads).is_some();
                let waited = key == model::DELETED
                    && was != Some(HIDDEN)
                    && lost(id, Some(&after[..]))
                    && now == Some(HIDDEN);
                if waited && !lost(&here, None) {
                    continue;
                }
                let open = |held: &Option<Held>| is_open_or_empty(key, held.as_ref());
                let waits = open(&made) && (open(&now) || open(&was));
                if made != now && waits && beside_cell(key).is_some() {
                    if was.as_ref().is_some_and(|was| !is_open(key, was)) {
                        entries.insert(entry_of(&under(&found.path, key)));
                        maps.push((here.clone(), key.clone(), was, false));
                    }
                    continue;
                }
                let place = (here.clone(), key.clone());
                let is_shown_again = left.shown_again.contains(&place);
                if is_shown_again && (found.made || hidden.is_some()) {
                    continue;
                }
                let made = (made.as_ref(), Some(&after[..]));
                let unchanged = match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => unchanged || is_shown_again,
                    Err(open) => return Ok(Err(open)),
                };
                if !found.made && was.as_ref() == made.0 && !unchanged {
                    continue;
                }
                if is_last_run(&found.path, key) {
                    if !unchanged {
                        continue;
                    }
                    if let Some(Held::Scalar(ScalarValue::Str(text))) = made.0
                        && let Ok(last) = serde_json::from_str::<crate::LastRun>(text)
                        && last.run.is_some_and(|id| left.runs.contains(&id))
                    {
                        left.last_run = true;
                        continue;
                    }
                }
                let newer_draft =
                    is_draft(&found.path) && app_draft::other_begun_since(doc, key, &after);
                if !unchanged {
                    let returned = (was.as_ref(), Some(&before[..]));
                    let returned = (open(&was) && open(&now) && beside_cell(key).is_some())
                        || alike(doc, returned, (now.as_ref(), None))?;
                    if !found.made && !newer_draft && returned {
                        continue;
                    }
                    if !left.ends {
                        return Err(Error::Conflict);
                    }
                    kept.push(entry_of(&under(&found.path, key)));
                    continue;
                }
                if !found.made && was.is_some() && newer_draft {
                    if !left.ends {
                        return Err(Error::Conflict);
                    }
                    kept.push(entry_of(&under(&found.path, key)));
                    continue;
                }
                if !found.made {
                    left.lifts |= key == role::PROTECTED && was != Some(HIDDEN);
                    if key == model::DELETED && was != Some(HIDDEN) {
                        let marks = [model::LOST, model::UNDONE].into_iter();
                        let stale = marks.filter(|mark| held(doc, &here, mark, None).is_some());
                        maps.extend(stale.map(|mark| (here.clone(), mark.to_owned(), None, false)));
                    }
                    entries.insert(entry_of(&under(&found.path, key)));
                    let hides = hidden.is_some();
                    match hides {
                        true => left.shown_again.insert(place),
                        false => left.shown_again.remove(&place),
                    };
                    maps.push((here.clone(), key.clone(), hidden.or(was), hides));
                }
            }
        }
        for stay in &mut kept {
            if let Some(whole) = entries.iter().find(|entry| stay.starts_with(entry)) {
                stay.clone_from(whole);
            }
        }
        for stay in kept {
            entries.remove(&stay);
            let shown = entry_at(doc, &stay, None).is_some_and(|now| !is_deleted(doc, &now));
            let Some((key, path)) = stay.split_last() else {
                continue;
            };
            let map = path
                .iter()
                .try_fold(ROOT, |map, key| by_key(doc, &map, key, None));
            maps.retain(|(at, of, _, _)| Some(at) != map.as_ref() || of != key);
            left.cells.insert((path.join(" "), key.clone()), shown);
        }
        let mut texts = 0;
        let mut sequences = staying.sequences;
        for (id, found) in &touched {
            if found.items
                && !found.made
                && let Some(aligned) = aligned.get(id)
                && let Some(here) = &aligned.here
                && then.at(&found.path).as_ref() == Some(id)
                && since.at(&found.path).as_ref() == Some(id)
            {
                entries.insert(entry_of(&found.path));
                let (rewrite, left) = aligned.rewrite();
                texts += left;
                sequences.push((here.clone(), rewrite));
            }
        }
        Ok(Ok(Self {
            entries,
            texts,
            blocks,
            maps,
            start: chosen.start.clone().unwrap_or_default(),
            sequences,
            before,
            after,
        }))
    }

    fn write(mut self, doc: &mut AutoCommit, gone: &Gone) -> Result<Made, Error> {
        let mut copies = Made::default();
        let hides =
            |key: &str, value: &Option<Held>| key == model::DELETED && *value == Some(HIDDEN);
        self.maps
            .sort_by_key(|(_, key, value, _)| !hides(key, value));
        for (map, key, value, hidden) in self.maps {
            let then = if hidden { &self.start } else { &self.before };
            let shared = by_key(doc, &map, &key, None).filter(|_| always_there(&map, &key));
            match value {
                Some(Held::Object(_, from)) if let Some(shared) = shared => {
                    refill(doc, &shared, from, then, &mut copies)?;
                }
                Some(value) => put(doc, &map, &key, value, then, &mut copies)?,
                None => leave(doc, &map, &key, &self.after, gone)?,
            }
        }
        for (sequence, rewrite) in self.sequences {
            rewrite.write(doc, &sequence, &self.before, &mut copies)?;
        }
        Ok(copies)
    }
}

fn sets_removed_line(doc: &AutoCommit, found: &Touched, here: &ObjId) -> bool {
    let line = matches!(&found.path[..], [_, _, Step::Key(lines), _] if lines == LINES);
    line && !found.keys.contains(model::DELETED)
        && held(doc, here, model::DELETED, None) == Some(HIDDEN)
}

fn concealed(now: &Moment, path: &[Step]) -> bool {
    let mut within = (1..=path.len()).filter_map(|end| now.at(&path[..end]));
    within.any(|map| now.held(&map, model::DELETED) == Some(HIDDEN))
}

fn placed(doc: &AutoCommit, document: &Document, path: &[Step]) -> bool {
    match (document, path) {
        (Document::Workspace | Document::Area(_), [_, _, ..]) => true,
        (Document::Table(_), [_, _, _, _, ..]) => {
            by_keys(doc, &path[..4], None).is_some_and(|row| {
                held(doc, &row, model::WRITTEN, None) == Some(Held::Scalar(true.into()))
                    || held(doc, &row, row_move::CAME_FROM, None).is_some()
            })
        }
        _ => false,
    }
}

fn leave(
    doc: &mut AutoCommit,
    map: &ObjId,
    key: &str,
    after: &[ChangeHash],
    gone: &Gone,
) -> Result<(), Error> {
    let entries = by_key(doc, map, key, None).filter(|_| always_there(map, key));
    let (Some(entries), Some(made)) = (entries, by_key(doc, map, key, Some(after))) else {
        return patch::remove(doc, map, key);
    };
    for id in doc.keys_at(&made, after).collect::<Vec<_>>() {
        if !gone.iter().any(|(on, held)| *on == key && *held == id) {
            patch::remove(doc, &entries, &id)?;
        }
    }
    Ok(())
}

fn refill(
    doc: &mut AutoCommit,
    map: &ObjId,
    from: ObjId,
    before: &[ChangeHash],
    copies: &mut Made,
) -> Result<(), Error> {
    let was: BTreeMap<String, Held> = fields(doc, &from, Some(before)).into_iter().collect();
    for gone in doc.keys(map).collect::<Vec<_>>() {
        if !was.contains_key(&gone) {
            doc.delete(map, gone)?;
        }
    }
    for (key, value) in was {
        let now = held(doc, map, &key, None);
        if !alike(doc, (Some(&value), Some(before)), (now.as_ref(), None))? {
            put(doc, map, &key, value, before, copies)?;
        }
    }
    if from != *map {
        copies.0.push((from, map.clone()));
    }
    Ok(())
}

fn is_deleted(doc: &AutoCommit, held: &Held) -> bool {
    let Held::Object(ObjType::Map, id) = held else {
        return false;
    };
    self::held(doc, id, model::DELETED, None) == Some(Held::Scalar(true.into()))
}

fn under(path: &[Step], key: &str) -> Vec<Step> {
    let key = Step::Key(key.to_owned());
    path.iter().cloned().chain([key]).collect()
}

fn idle(
    touched: &BTreeMap<ObjId, Touched>,
    [before, after, current]: [&Moment; 3],
    aligned: &HashMap<&ObjId, Aligned>,
) -> Result<Vec<Vec<Step>>, Error> {
    let doc = current.doc;
    let mut idle = Vec::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        let here = current.walk(&found.path, aligned);
        for key in &found.keys {
            let was = before.held(id, key);
            let made = after.held(id, key);
            let (then, since) = ((was.as_ref(), before.heads), (made.as_ref(), after.heads));
            if was == made || !alike(doc, then, since)? {
                continue;
            }
            let now = here.as_ref().and_then(|here| current.held(here, key));
            if !alike(doc, since, (now.as_ref(), None))? {
                idle.push(under(&found.path, key));
            }
        }
    }
    Ok(idle)
}

fn unchanged(
    doc: &AutoCommit,
    (made, after): (Option<&Held>, Heads),
    now: Option<&Held>,
    copies: &Copies,
) -> Settled<bool> {
    let same = match (made, now) {
        (Some(Held::Object(_, made)), Some(Held::Object(_, now))) => copies.same(doc, made, now),
        _ => Ok(false),
    };
    if matches!(same, Ok(true)) || alike(doc, (made, after), (now, None))? {
        return Ok(Ok(true));
    }
    Ok(same)
}
