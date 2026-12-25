use std::collections::BTreeMap;
use std::sync::LazyLock;

#[cfg(debug_assertions)]
use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{ActorId, AutoCommit, Change, ChangeHash, ObjId, ObjType, ROOT, ReadDoc};
use sha2::{Digest, Sha256};

use crate::model::{self, APPS, AREAS, BLOCKS, PAGES, TABLES, VIEWS};
use crate::{
    Document, Error, agent, agent_grant, app, app_draft, app_files, automation, capability,
    capability_folder, capability_set, comment, link_index, proposal, role, section_value, source,
    source_tab,
};

pub(crate) const WORKSPACE: &[&str] = &[
    AREAS,
    TABLES,
    APPS,
    link_index::LINKS,
    proposal::PROPOSALS,
    role::ROLES,
    agent::AGENTS,
    agent_grant::GRANTS,
    automation::AUTOMATIONS,
    section_value::REGISTRY,
];
pub(crate) const AREA: &[&str] = &[
    PAGES,
    source::SOURCES,
    capability::CODES,
    capability_set::SETS.map,
    capability_folder::CLIS.map,
    capability_folder::FOLDERS.map,
];
pub(crate) const PAGE: &[&str] = &[BLOCKS, VIEWS];
pub(crate) const TABLE: &[&str] = &[BLOCKS, VIEWS];
pub(crate) const APP: &[&str] = &[
    VIEWS,
    app_files::FILES,
    app_files::ASSETS,
    app::CONNECTIONS,
    app_draft::VERSIONS,
    app_draft::DRAFTS,
];
pub(crate) const SOURCE: &[&str] = &[source_tab::TABS];
pub(crate) const COMMENTS: &[&str] = &[comment::COMMENTS];
pub(crate) const CODE: &[&str] = &[];

pub(crate) fn names(document: &Document) -> &'static [&'static str] {
    match document {
        Document::Comments(_) => COMMENTS,
        Document::Workspace => WORKSPACE,
        Document::Area(_) => AREA,
        Document::Page(_) => PAGE,
        Document::Table(_) => TABLE,
        Document::App(_) => APP,
        Document::Source(_) => SOURCE,
        Document::Code(_) => CODE,
    }
}

pub(crate) fn seed(text: &str) -> [u8; 16] {
    let hash = Sha256::digest(text);
    std::array::from_fn(|at| hash[at])
}

pub(crate) fn begin(
    seed: [u8; 16],
    fields: &[(&str, &str)],
    maps: &[&str],
) -> Result<AutoCommit, Error> {
    let mut doc = model::document(&ActorId::from(&seed[..]));
    for (key, value) in fields {
        doc.put(ROOT, *key, *value)?;
    }
    for map in maps {
        doc.put_object(ROOT, *map, ObjType::Map)?;
    }
    doc.commit_with(CommitOptions::default().with_time(0));
    Ok(doc)
}

static CHANGES: LazyLock<BTreeMap<&'static str, Change>> = LazyLock::new(|| {
    let all = [WORKSPACE, AREA, PAGE, TABLE, APP, SOURCE, COMMENTS]
        .into_iter()
        .flatten();
    all.map(|name| {
        let mut doc = begin(seed(&format!("root/{name}")), &[], &[name])
            .expect("a new document takes every key");
        (*name, doc.get_changes(&[]).remove(0))
    })
    .collect()
});

pub(crate) fn is_name(key: &str) -> bool {
    CHANGES.contains_key(key)
}

pub(crate) fn is_shared(doc: &AutoCommit, name: &str) -> bool {
    let author = CHANGES[name].actor_id();
    matches!(model::child(doc, &ROOT, name), Some(ObjId::Id(_, by, _)) if by == *author)
}

pub(crate) fn is_fixed(hash: &ChangeHash) -> bool {
    CHANGES.values().any(|change| change.hash() == *hash)
}

pub(crate) fn chunk(names: &[&str]) -> Vec<u8> {
    let changes = names.iter().map(|name| CHANGES[name].raw_bytes());
    changes.collect::<Vec<_>>().concat()
}

pub(crate) fn heads(doc: &mut AutoCommit) -> Vec<ChangeHash> {
    let mut heads = doc.get_heads();
    heads.retain(|hash| !is_fixed(hash));
    heads
}

pub(crate) fn complete(
    doc: &mut AutoCommit,
    names: &[&'static str],
) -> Result<Vec<&'static str>, Error> {
    let mut added = names.to_vec();
    added.retain(|name| !matches!(doc.get(ROOT, *name), Ok(Some(_))));
    if !added.is_empty() {
        let changes = added.iter().map(|name| CHANGES[name].clone());
        doc.apply_changes(changes)?;
    }
    Ok(added)
}

pub(crate) fn complete_shown(doc: &mut AutoCommit, names: &[&'static str]) -> Result<(), Error> {
    let mut heads = doc.get_heads();
    let known = heads.len();
    for name in names {
        if doc.get(ROOT, *name)?.is_none() {
            heads.push(CHANGES[name].hash());
        }
    }
    if heads.len() > known {
        doc.integrate();
        let missing = heads[known..].iter();
        let missing: Vec<_> = missing
            .filter(|hash| doc.get_change_by_hash(hash).is_none())
            .collect();
        let missing = CHANGES
            .values()
            .filter(|change| missing.contains(&&change.hash()));
        doc.apply_changes(missing.cloned())?;
        doc.isolate(&heads);
    }
    Ok(())
}

#[cfg(debug_assertions)]
pub(crate) fn check(document: &Document, doc: &mut AutoCommit, made: &ChangeHash, returns: bool) {
    let names = names(document);
    for name in names {
        assert!(
            model::child(doc, &ROOT, name).is_some(),
            "{document:?} has no root map {name}: create it with root_map::document"
        );
    }
    let change = doc.get_change_by_hash(made).expect("the change just made");
    let shared = |at: &ObjId| {
        names
            .iter()
            .any(|name| model::child(doc, &ROOT, name).as_ref() == Some(at))
    };
    let first = change.deps().iter().all(is_fixed);
    for operation in change.decode().operations {
        let (OpType::Make(kind), Key::Map(key)) = (operation.action, operation.key) else {
            continue;
        };
        let ObjectId::Id(OpId(counter, actor)) = &operation.obj else {
            let back = returns && !names.contains(&key.as_str());
            assert!(
                back || first && kind != ObjType::Map,
                "{document:?} makes its root map {key} on first use: name it in root_map::names"
            );
            continue;
        };
        let new = actor == change.actor_id() && *counter >= change.start_op().get();
        assert!(
            new || returns
                || !matches!(kind, ObjType::Map | ObjType::List)
                || crate::ActionId::parse(&key).is_some()
                || shared(&crate::patch::object(&operation.obj)),
            "{document:?} makes the map {key} of an older entry on first use: make it with the entry"
        );
    }
}

pub(crate) fn document(names: &[&'static str], device: &ActorId) -> AutoCommit {
    let mut doc = model::document(device);
    complete(&mut doc, names).expect("a new document takes every fixed change");
    doc
}
