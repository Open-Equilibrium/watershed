use std::collections::{BTreeMap, BTreeSet, HashSet};

use automerge::transaction::{CommitOptions, Transactable};
use automerge::{ActorId, AutoCommit, Change, ChangeHash, ObjId, ObjType, ROOT, ReadDoc};
use sha2::{Digest, Sha256};

use crate::copies::{Held, fields};
use crate::model::DELETED;
use crate::order::Order;
use crate::row_page::has_content;
use crate::section::copy_between;
use crate::template::Names;
use crate::{Error, model, patch, root_map};

const BEGUN: &str = "begun";
const RANKS: i64 = 256;

pub(crate) type Entry = (&'static str, String);
pub(crate) type Begun = BTreeMap<Entry, Vec<Change>>;
type Source<'a> = (&'a AutoCommit, &'a ObjId);

fn written_as(
    base: &mut AutoCommit,
    actor: &[u8; 16],
    write: &impl Fn(&mut AutoCommit) -> Result<(), Error>,
) -> Result<Option<(AutoCommit, Change)>, Error> {
    let mut doc = model::written_by(&ActorId::from(&actor[..]), base.fork())?;
    write(&mut doc)?;
    let made = doc.commit_with(CommitOptions::default().with_time(0));
    let change = made.and_then(|made| doc.get_change_by_hash(&made));
    Ok(change.map(|change| (doc, change)))
}

fn fixed_change(
    base: &mut AutoCommit,
    write: impl Fn(&mut AutoCommit) -> Result<(), Error>,
) -> Result<Option<(AutoCommit, Change)>, Error> {
    let Some((_, draft)) = written_as(base, &[0; 16], &write)? else {
        return Ok(None);
    };
    let digest = Sha256::digest(draft.raw_bytes());
    let actor = std::array::from_fn(|at| digest[at]);
    written_as(base, &actor, &write)
}

fn within(doc: &AutoCommit, place: &[String]) -> Result<ObjId, Error> {
    let mut held = place.iter();
    let found = held.try_fold(ROOT, |map, key| model::child(doc, &map, key));
    found.ok_or(Error::NotFound)
}

fn frame(doc: &mut AutoCommit, source: Source, place: &[String]) -> Result<(), Error> {
    let (id, above) = place.split_last().ok_or(Error::NotFound)?;
    let above = within(doc, above)?;
    let to = doc.put_object(above, id.as_str(), ObjType::Map)?;
    for (key, value) in fields(source.0, source.1, None) {
        if let Held::Object(kind, _) = value {
            doc.put_object(&to, key, kind)?;
        }
    }
    Ok(())
}

fn fill_values(doc: &mut AutoCommit, source: Source, to: &ObjId) -> Result<(), Error> {
    for (key, value) in fields(source.0, source.1, None) {
        if let Held::Scalar(value) = value
            && crate::chart::reader_of(&key).is_none()
        {
            doc.put(to, key, value)?;
        }
    }
    Ok(())
}

fn fill(doc: &mut AutoCommit, (part, from): Source, place: &[String]) -> Result<(), Error> {
    let to = within(doc, place)?;
    fill_values(doc, (part, from), &to)?;
    let mut long = Vec::new();
    for (key, value) in fields(part, from, None) {
        let Held::Object(kind, from) = value else {
            continue;
        };
        let to = model::child(doc, &to, &key).ok_or(Error::NotFound)?;
        match kind {
            ObjType::Map | ObjType::Table => fill_values(doc, (part, &from), &to)?,
            ObjType::Text | ObjType::List => long.push((kind, from, to)),
        }
    }
    for (kind, from, to) in long {
        match kind {
            ObjType::Text => copy_between(part, &from, doc, &to, &Names::default())?,
            _ => patch::copy(part, &from, doc, &to, &Names::default())?,
        }
    }
    Ok(())
}

fn begun(
    base: &mut AutoCommit,
    (part, from): Source,
    place: &[String],
    hidden: bool,
) -> Result<Vec<Change>, Error> {
    let framed = fixed_change(base, |doc| frame(doc, (part, from), place))?;
    let Some((mut framed, first)) = framed else {
        return Ok(Vec::new());
    };
    let filled = fixed_change(&mut framed, |doc| {
        fill(doc, (part, from), place)?;
        if hidden {
            let entry = within(doc, place)?;
            doc.put(entry, DELETED, true)?;
        }
        Ok(())
    })?;
    let mut changes = vec![first];
    changes.extend(filled.map(|(_, change)| change));
    for (key, value) in fields(part, from, None) {
        let Held::Object(ObjType::Map, held) = value else {
            continue;
        };
        for (id, value) in fields(part, &held, None) {
            let Held::Object(kind, from) = value else {
                continue;
            };
            debug_assert_eq!(kind, ObjType::Map, "{key} holds entries");
            let place = [place, &[key.clone(), id]].concat();
            changes.extend(begun(&mut framed, (part, &from), &place, false)?);
        }
    }
    Ok(changes)
}

pub(crate) fn is_begun(doc: &AutoCommit) -> bool {
    matches!(doc.get(ROOT, BEGUN), Ok(Some(_)))
}

pub(crate) fn once_begun(
    doc: &mut AutoCommit,
    heads: Vec<ChangeHash>,
) -> Result<Vec<ChangeHash>, Error> {
    if !is_begun(doc) || !model::has_all(doc, &heads) || doc.get_at(ROOT, BEGUN, &heads)?.is_some()
    {
        return Ok(heads);
    }
    let then = model::earlier(doc, &heads)?;
    if has_content(&then, &Order::read(&then)) {
        return Ok(heads);
    }
    let mut first: HashSet<ChangeHash> = HashSet::new();
    for change in doc.get_changes(&[]) {
        let is_fixed = change.message().is_none() && change.timestamp() == 0;
        if is_fixed && change.deps().iter().all(|on| first.contains(on)) {
            first.insert(change.hash());
        }
    }
    let all: Vec<ChangeHash> = heads.into_iter().chain(first).collect();
    Ok(root_map::heads(&mut model::only_until(doc, &all)?))
}

fn below_every_person(doc: &mut AutoCommit) -> Result<(), Error> {
    for rank in 0..RANKS {
        doc.put(ROOT, BEGUN, rank)?;
    }
    Ok(())
}

pub(crate) struct Part {
    pub(crate) doc: AutoCommit,
    pub(crate) entries: BTreeSet<Entry>,
    pub(crate) kept: Begun,
    pub(crate) tied: bool,
    pub(crate) hidden: bool,
}

pub(crate) fn begin(
    doc: &mut AutoCommit,
    base: &mut AutoCommit,
    mut part: Part,
) -> Result<Vec<(Option<Entry>, Change)>, Error> {
    if part.entries.is_empty() {
        return Ok(Vec::new());
    }
    let first = match is_begun(doc) {
        true => None,
        false => fixed_change(base, below_every_person)?,
    };
    let mut changes: Vec<_> = first
        .map(|(_, change)| (None, change))
        .into_iter()
        .collect();
    for entry in &part.entries {
        let begun = match part.kept.remove(entry) {
            Some(kept) => kept,
            None => {
                let (map, id) = entry;
                let from = model::live(&part.doc, map, id).ok_or(Error::NotFound)?;
                begun(
                    base,
                    (&part.doc, &from),
                    &[(*map).to_owned(), id.clone()],
                    part.hidden,
                )?
            }
        };
        let named = begun.into_iter();
        changes.extend(named.map(|change| (Some(entry.clone()), change)));
    }
    doc.apply_changes(changes.iter().map(|(_, change)| change.clone()))?;
    Ok(changes)
}
