use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::{CommitOptions, Transactable};
use automerge::{
    ActorId, AutoCommit, Change, ChangeHash, ObjId, ObjType, PatchAction, Prop, ReadDoc,
};
use sha2::{Digest, Sha256};

use crate::copies::{Held, alike_but, fields};
use crate::database;
use crate::model::{self, BLOCKS, DELETED, SORT, VIEWS, WRITTEN};
use crate::order::Order;
use crate::patch;
use crate::role::Scope;
use crate::root_map::seed;
use crate::row_page::{has_content, holder};
use crate::section::{value_runs, without_shown};
use crate::sort_key::as_placed;
use crate::store::Store;
use crate::template::Names;
use crate::template_read::Threads;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{BlockId, BlockKind, Changed, Document, Error, Mutation, PageId, Permission, View};

const SETTING: &str = "page-template";
const SEAL: &str = "page-template";
const MOST_BLOCKS: usize = 200;
const OWN_TABLES: &str = "Every row would get its own copy of the Tables and Apps of this template. Keep one Table and show it on the template, filtered by \u{201c}this row\u{201d}.";
const WAY_OUT: &str =
    "Somebody who may read it can write on the Page first, or let this Role read the template.";
const TOO_MANY: &str = "A template with more than 200 Blocks cannot be shown on the Pages of rows.";

type Version = (PageId, Vec<ChangeHash>);
type Entry = (&'static str, String);
type Begun = BTreeMap<Entry, Vec<Change>>;

#[derive(Default)]
pub(crate) struct Follows {
    checked: Option<u64>,
    template: Option<Version>,
    seals: Vec<ChangeHash>,
    pub(crate) shows: Option<PageId>,
    unstored: Vec<(Option<Entry>, Change)>,
    sealed: Option<AutoCommit>,
    differs: Option<Entry>,
    tied: bool,
    valued: BTreeSet<BlockId>,
}

fn fixed_id(page: &PageId, part: &str) -> String {
    let digest = u128::from_be_bytes(seed(&format!("page-template/{page}/{part}")));
    format!("{digest:032x}")
}

pub(crate) fn set(doc: &mut AutoCommit, table: &BlockId, template: &PageId) -> Result<(), Error> {
    let entry = database::entry(doc, table)?;
    doc.put(&entry, SETTING, template.as_str())?;
    Ok(())
}

pub(crate) fn setting(doc: &AutoCommit, table: &BlockId) -> Option<PageId> {
    let entry = database::entry(doc, table).ok()?;
    let id = model::string(doc, &entry, SETTING)?;
    (!id.is_empty()).then(|| PageId::stored(&id))
}

fn refused(sentence: &str) -> Error {
    Error::Refused(sentence.into())
}

fn untimed(message: Option<&str>) -> CommitOptions {
    let options = CommitOptions::default().with_time(0);
    match message {
        Some(message) => options.with_message(message),
        None => options,
    }
}

fn written_as(
    base: &mut AutoCommit,
    actor: &[u8; 16],
    write: &impl Fn(&mut AutoCommit) -> Result<(), Error>,
) -> Result<Option<(AutoCommit, Change)>, Error> {
    let mut doc = model::written_by(&ActorId::from(&actor[..]), base.fork())?;
    write(&mut doc)?;
    let made = doc.commit_with(untimed(None));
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

fn write_text(
    target: &mut AutoCommit,
    to: &ObjId,
    source: &AutoCommit,
    from: &ObjId,
) -> Result<(), Error> {
    let held: Vec<_> = target.spans(to)?.collect();
    if held == source.spans(from)?.collect::<Vec<_>>() {
        return Ok(());
    }
    let long = isize::try_from(target.length(to)).map_err(|_| Error::TooLarge)?;
    target.splice_text(to, 0, long, "")?;
    crate::section::copy_between(source, from, target, to, &Names::default())
}

fn write_like(
    target: &mut AutoCommit,
    to: &ObjId,
    source: &AutoCommit,
    from: &ObjId,
) -> Result<(), Error> {
    let mut wanted = fields(source, from, None);
    wanted.retain(|(key, _)| !names_a_reader(key));
    let keys: BTreeSet<&str> = wanted.iter().map(|(key, _)| key.as_str()).collect();
    let mut held: Vec<String> = target.keys(to).collect();
    held.retain(|key| !names_a_reader(key));
    for gone in held.iter().filter(|key| !keys.contains(key.as_str())) {
        target.delete(to, gone.as_str())?;
    }
    for (key, value) in &wanted {
        let now = crate::inverse::held(target, to, key, None);
        match (value, now) {
            (Held::Scalar(value), now) => {
                if now.as_ref() != Some(&Held::Scalar(value.clone())) {
                    target.put(to, key.as_str(), value.clone())?;
                }
            }
            (Held::Object(ObjType::Text, from), Some(Held::Object(ObjType::Text, to))) => {
                write_text(target, &to, source, from)?;
            }
            (Held::Object(ObjType::Map, from), Some(Held::Object(ObjType::Map, to))) => {
                write_like(target, &to, source, from)?;
            }
            (Held::Object(kind, from), _) => {
                let made = target.put_object(to, key.as_str(), *kind)?;
                patch::copy(source, from, target, &made, &Names::default())?;
            }
        }
    }
    Ok(())
}

fn copies_block(view: &View) -> bool {
    !matches!(view.kind, BlockKind::Database | BlockKind::App)
}

fn entries_of(view: &View, name: impl Fn(&str) -> String) -> Vec<Entry> {
    let mut entries = vec![(VIEWS, name(view.id.as_str()))];
    if copies_block(view) {
        entries.push((BLOCKS, name(view.block.as_str())));
    }
    entries
}

fn frame(doc: &mut AutoCommit, part: &AutoCommit, (map, id): &Entry) -> Result<(), Error> {
    let from = model::live(part, map, id).ok_or(Error::NotFound)?;
    let to = model::insert(doc, map, id, &[])?;
    for (key, value) in fields(part, &from, None) {
        if let Held::Object(kind, _) = value {
            doc.put_object(&to, key, kind)?;
        }
    }
    Ok(())
}

fn fill(doc: &mut AutoCommit, part: &AutoCommit, (map, id): &Entry) -> Result<(), Error> {
    let from = model::live(part, map, id).ok_or(Error::NotFound)?;
    let to = model::child(doc, &model::top(doc, map)?, id).ok_or(Error::NotFound)?;
    write_like(doc, &to, part, &from)
}

fn begun(base: &mut AutoCommit, part: &AutoCommit, place: &Entry) -> Result<Vec<Change>, Error> {
    let Some((mut framed, first)) = fixed_change(base, |doc| frame(doc, part, place))? else {
        return Ok(Vec::new());
    };
    let filled = fixed_change(&mut framed, |doc| fill(doc, part, place))?;
    let filled = filled.map(|(_, change)| change);
    Ok(std::iter::once(first).chain(filled).collect())
}

fn is_held(doc: &AutoCommit, map: &str, id: &str) -> bool {
    model::top(doc, map).is_ok_and(|top| model::child(doc, &top, id).is_some())
}

fn seal(doc: &mut AutoCommit) -> Result<Change, Error> {
    let mut heads: Vec<String> = doc.get_heads().iter().map(ToString::to_string).collect();
    heads.sort();
    let actor = ActorId::from(&seed(&heads.concat())[..]);
    let mut sealed = model::written_by(&actor, doc.fork())?;
    let made = sealed.empty_change(untimed(Some(SEAL)));
    let change = sealed.get_change_by_hash(&made);
    let change = change.ok_or_else(|| Error::Document("a change just made is gone".into()))?;
    doc.apply_changes([change.clone()])?;
    Ok(change)
}

struct Part {
    doc: AutoCommit,
    entries: BTreeSet<Entry>,
    kept: Begun,
    tied: bool,
}

fn turn_into(
    doc: &mut AutoCommit,
    base: &mut AutoCommit,
    mut part: Part,
) -> Result<Vec<(Option<Entry>, Change)>, Error> {
    let shown = Order::read(doc).window(0, usize::MAX);
    let mut gone: BTreeSet<Entry> = BTreeSet::new();
    for view in &shown {
        gone.extend(entries_of(view, str::to_owned));
    }
    gone.retain(|entry| !part.entries.contains(entry));
    let is_held = |(map, id): &&Entry| is_held(doc, map, id);
    let (held, new): (Vec<_>, Vec<_>) = part.entries.iter().partition(is_held);
    let mut changes = Vec::new();
    if !held.is_empty() || !gone.is_empty() {
        let renewed = fixed_change(doc, |doc| {
            for (map, id) in &gone {
                if let Some(entry) = model::live(doc, map, id) {
                    doc.put(&entry, DELETED, true)?;
                }
            }
            held.iter()
                .try_for_each(|entry| fill(doc, &part.doc, entry))
        })?;
        changes.extend(renewed.map(|(_, change)| (None, change)));
    }
    for entry in new {
        let begun = match part.kept.remove(entry) {
            Some(kept) => kept,
            None => begun(base, &part.doc, entry)?,
        };
        let named = begun
            .into_iter()
            .map(|change| (Some(entry.clone()), change));
        changes.extend(named);
    }
    if !changes.is_empty() {
        doc.apply_changes(changes.iter().map(|(_, change)| change.clone()))?;
        changes.push((None, seal(doc)?));
    }
    Ok(changes)
}

fn changed_between(
    doc: &mut AutoCommit,
    then: &[ChangeHash],
    now: &[ChangeHash],
) -> Option<BTreeSet<String>> {
    if !then
        .iter()
        .all(|hash| doc.get_change_by_hash(hash).is_some())
    {
        return None;
    }
    let mut changed = BTreeSet::new();
    for patch in doc.diff(then, now) {
        let key = match (patch.path.get(1), &patch.action) {
            (Some((_, Prop::Map(id))), _) => id.clone(),
            (None, PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key })
                if patch.path.len() == 1 =>
            {
                key.clone()
            }
            _ => return None,
        };
        changed.insert(key);
    }
    Some(changed)
}

fn valued_in(doc: &AutoCommit) -> BTreeSet<BlockId> {
    let views = Order::read(doc).window(0, usize::MAX).into_iter();
    let sections = views.filter(|view| view.kind == BlockKind::Section);
    sections
        .map(|view| view.block)
        .filter(|block| {
            let text = model::section_object(doc, block.as_str());
            text.is_some_and(|text| value_runs(doc, &text).is_ok_and(|runs| !runs.is_empty()))
        })
        .collect()
}

fn seals(doc: &mut AutoCommit) -> Vec<ChangeHash> {
    let changes = doc.get_changes_meta(&[]).into_iter();
    changes
        .filter(|change| change.message.as_deref() == Some(SEAL))
        .map(|change| change.hash)
        .collect()
}

fn is_shown(doc: &AutoCommit, entry: &Held) -> bool {
    match entry {
        Held::Object(_, entry) => {
            crate::inverse::held(doc, entry, DELETED, None) != Some(Held::Scalar(true.into()))
        }
        Held::Scalar(_) => false,
    }
}

fn shown_in(doc: &AutoCommit, map: &str) -> Vec<(String, Held)> {
    let top = crate::inverse::by_key(doc, &automerge::ROOT, map, None);
    let mut entries = top.map_or_else(Vec::new, |top| fields(doc, &top, None));
    entries.retain(|(_, entry)| is_shown(doc, entry));
    entries
}

fn shown_at(doc: &AutoCommit, map: &str, id: &str) -> Option<Held> {
    let top = crate::inverse::by_key(doc, &automerge::ROOT, map, None)?;
    crate::inverse::held(doc, &top, id, None).filter(|entry| is_shown(doc, entry))
}

fn names_a_reader(key: &str) -> bool {
    crate::chart::reader_of(key).is_some()
}

fn is_like(
    (before, then): (&AutoCommit, Option<&Held>),
    (doc, now): (&AutoCommit, Option<&Held>),
) -> Result<bool, Error> {
    let (then, now) = ((before, then, None), (doc, now, None));
    alike_but(then, now, names_a_reader, without_shown)
}

fn difference(before: &AutoCommit, doc: &AutoCommit) -> Result<Option<Entry>, Error> {
    for map in [VIEWS, BLOCKS] {
        let (then, now) = (shown_in(before, map), shown_in(doc, map));
        for at in 0..then.len().max(now.len()) {
            let (id, then) = then.get(at).map(|(id, then)| (id, then)).unzip();
            let (also, now) = now.get(at).map(|(id, now)| (id, now)).unzip();
            if id != also || !is_like((before, then), (doc, now))? {
                return Ok(id.or(also).map(|id| (map, id.clone())));
            }
        }
    }
    Ok(None)
}

impl Follows {
    pub(crate) fn take_unstored(&mut self) -> Vec<Change> {
        let unstored = std::mem::take(&mut self.unstored).into_iter();
        unstored.map(|(_, change)| change).collect()
    }

    fn begins(&self) -> bool {
        !self.unstored.is_empty()
    }

    fn begun(&self) -> Begun {
        let mut begun = Begun::new();
        for (entry, change) in &self.unstored {
            if let Some(entry) = entry {
                begun.entry(entry.clone()).or_default().push(change.clone());
            }
        }
        begun
    }

    fn is_as_sealed(&mut self, doc: &AutoCommit) -> Result<bool, Error> {
        let before = match self.sealed.take() {
            Some(before) => before,
            None => {
                let mut before = doc.clone();
                before.rollback();
                let mut heads = before.get_heads();
                heads.sort();
                self.seals.sort();
                match heads == self.seals {
                    true => before,
                    false => before.fork_at(&self.seals)?,
                }
            }
        };
        if let Some((map, id)) = &self.differs {
            let (then, now) = (shown_at(&before, map, id), shown_at(doc, map, id));
            if !is_like((&before, then.as_ref()), (doc, now.as_ref()))? {
                self.sealed = Some(before);
                return Ok(false);
            }
        }
        self.differs = difference(&before, doc)?;
        self.sealed = Some(before);
        Ok(self.differs.is_none())
    }
}

fn hidden(table: &str) -> String {
    format!(
        "This Page shows the Page template of \u{201c}{table}\u{201d}, which this Role may not read."
    )
}

impl<S: Store> Workspace<S> {
    pub(crate) fn place_scope(&mut self, page: &PageId) -> Result<Scope, Error> {
        let row = self.row_of(page)?;
        Ok(row.map_or_else(
            || Scope::Page(page.clone()),
            |(table, _)| Scope::Table(table),
        ))
    }

    pub(crate) fn hidden_template(
        &mut self,
        permission: &Permission,
        page: &PageId,
    ) -> Result<Option<String>, Error> {
        if matches!(permission, Permission::Owner) || self.template_on(page)?.is_none() {
            return Ok(None);
        }
        self.page_doc(page)?;
        let loaded = &self.docs[&Document::Page(page.clone())];
        let Some(template) = loaded.follows.shows.clone() else {
            return Ok(None);
        };
        let place = self.place_scope(page)?;
        let template = Scope::Page(template);
        if !self.permission_allows(permission, &place)?.read
            || self.permission_allows(permission, &template)?.read
        {
            return Ok(None);
        }
        Ok(Some(hidden(&self.scope_name(&place)?)))
    }

    pub(crate) fn check_shown(
        &mut self,
        permission: &Permission,
        page: &PageId,
    ) -> Result<(), Error> {
        match self.hidden_template(permission, page)? {
            Some(told) => Err(refused(&format!("{told} {WAY_OUT}"))),
            None => Ok(()),
        }
    }

    pub(crate) fn told_of_template(
        &mut self,
        permission: &Permission,
        page: &PageId,
    ) -> Result<Option<String>, Error> {
        if let Some(told) = self.hidden_template(permission, page)? {
            return Ok(Some(told));
        }
        self.page_doc(page)?;
        let loaded = &self.docs[&Document::Page(page.clone())];
        let shows = loaded.follows.shows.clone();
        let title = shows.and_then(|template| self.any_page(&template));
        Ok(title.map(|(_, title)| {
            format!("From the Page template \u{201c}{title}\u{201d}, not written yet.")
        }))
    }

    pub(crate) fn follow(&mut self, page: &PageId) -> Result<(), Error> {
        let document = Document::Page(page.clone());
        let now = self.changes;
        let Some(loaded) = self.docs.get_mut(&document) else {
            return Ok(());
        };
        if loaded.follows.checked == Some(now) || loaded.doc.pending_ops() > 0 {
            return Ok(());
        }
        let first = loaded.follows.checked.replace(now).is_none();
        if holder(&loaded.doc, page).is_none() {
            return Ok(());
        }
        if first {
            loaded.follows.seals = seals(&mut loaded.doc);
        }
        let template = self.template_on(page)?;
        let version = match &template {
            Some(template) => {
                let doc = self.page_doc(template)?;
                let heads = match doc.pending_ops() {
                    0 => doc.get_heads(),
                    _ => Vec::new(),
                };
                Some((template.clone(), heads))
            }
            None => None,
        };
        let Some(loaded) = self.docs.get_mut(&document) else {
            return Ok(());
        };
        if loaded.follows.template == version {
            return Ok(());
        }
        if version.is_none() && loaded.follows.unstored.is_empty() {
            loaded.follows.template = None;
            loaded.follows.shows = None;
            return Ok(());
        }
        let before = std::mem::take(&mut loaded.follows);
        let mut loaded = self.begun_doc(&document)?;
        loaded.follows = Follows {
            checked: Some(now),
            template: version,
            ..Follows::default()
        };
        loaded.follows.seals = seals(&mut loaded.doc);
        let own = loaded.chunks > 0
            && match loaded.follows.seals.is_empty() {
                true => has_content(&loaded.doc, &Order::read(&loaded.doc)),
                false => !loaded.follows.is_as_sealed(&loaded.doc)?,
            };
        if let Some(template) = template.filter(|_| !own) {
            let part = self.template_part(&template, page, &before)?;
            let mut base = self.unwritten_row_page(page)?.doc;
            let first = match loaded.chunks {
                0 => loaded.doc.get_changes(&[]),
                _ => Vec::new(),
            };
            let tied = part.tied;
            #[cfg(debug_assertions)]
            let reused = !part.kept.is_empty();
            let mut changes = turn_into(&mut loaded.doc, &mut base, part)?;
            #[cfg(debug_assertions)]
            if reused {
                self.check_reused(&template, page, &changes)?;
            }
            if !changes.is_empty() {
                changes.splice(0..0, first.into_iter().map(|change| (None, change)));
            }
            loaded.follows = Follows {
                checked: loaded.follows.checked,
                template: loaded.follows.template.take(),
                seals: seals(&mut loaded.doc),
                shows: Some(template),
                unstored: changes,
                tied,
                valued: valued_in(&loaded.doc),
                ..Follows::default()
            };
        }
        self.docs.insert(document, loaded);
        Ok(())
    }

    #[cfg(debug_assertions)]
    fn check_reused(
        &mut self,
        template: &PageId,
        page: &PageId,
        changes: &[(Option<Entry>, Change)],
    ) -> Result<(), Error> {
        let mut anew = self.begun_doc(&Document::Page(page.clone()))?.doc;
        let mut base = self.unwritten_row_page(page)?.doc;
        let part = self.template_part(template, page, &Follows::default())?;
        let made = turn_into(&mut anew, &mut base, part)?;
        assert!(made == changes, "a Page shows what it would show anew");
        Ok(())
    }

    pub(crate) fn template_on(&mut self, page: &PageId) -> Result<Option<PageId>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        let Some(doc) = self.held(&Document::Table(table.clone()))? else {
            return Ok(None);
        };
        let entry = match database::row_exists(doc, &table, &row) {
            Ok(()) => database::any_row(doc, &table, &row),
            Err(_) => None,
        };
        let unwritten = entry.is_some_and(|entry| {
            crate::inverse::held(doc, &entry, WRITTEN, None) != Some(Held::Scalar(true.into()))
        });
        match setting(doc, &table).filter(|_| unwritten) {
            Some(template) if self.is_shown_template(&template)? => Ok(Some(template)),
            _ => Ok(None),
        }
    }

    fn is_shown_template(&mut self, template: &PageId) -> Result<bool, Error> {
        if !self.page_lives(template)? || self.template_of(template)?.as_ref() != Some(template) {
            return Ok(false);
        }
        let own = self.brought(template)?;
        Ok(own.tables.is_empty() && own.apps.is_empty())
    }

    pub(crate) fn table_shows(&mut self, table: &BlockId) -> Result<Option<PageId>, Error> {
        match setting(self.table_doc(table)?, table) {
            Some(template)
                if self.page_lives(&template)?
                    && self.template_of(&template)?.as_ref() == Some(&template) =>
            {
                Ok(Some(template))
            }
            _ => Ok(None),
        }
    }

    pub fn tables_showing(&mut self, template: &PageId) -> Result<Vec<BlockId>, Error> {
        let mut found = Vec::new();
        for entry in self.every_table()? {
            let table = Document::Table(entry.id.clone());
            let shows = self.visiting(table, |w| w.table_shows(&entry.id))?;
            if shows.as_ref() == Some(template) {
                found.push(entry.id);
            }
        }
        Ok(found)
    }

    pub(crate) fn check_still_shown(
        &mut self,
        mutation: &Mutation,
        written: &Written,
    ) -> Result<(), Error> {
        let parts = [Changed::Tables, Changed::Apps];
        let Some(page) = mutation.page() else {
            return Ok(());
        };
        if !parts.iter().any(|part| written.changed.contains(part)) || !self.page_lives(page)? {
            return Ok(());
        }
        let Some(template) = self.template_of(page)? else {
            return Ok(());
        };
        let own = self.brought(&template)?;
        if own.tables.is_empty() && own.apps.is_empty()
            || self.tables_showing(&template)?.is_empty()
        {
            return Ok(());
        }
        Err(refused(OWN_TABLES))
    }

    pub fn changed_with_template(
        &mut self,
        page: &PageId,
        changed: &[Changed],
    ) -> Result<Vec<Changed>, Error> {
        if self.row_of(page)?.is_none() {
            return Ok(Vec::new());
        }
        if changed.contains(&Changed::Templates) {
            return Ok(vec![Changed::Views(page.clone())]);
        }
        let Some(template) = self.template_on(page)? else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for change in changed {
            match change {
                Changed::Views(known) if *known == template => {
                    found.push(Changed::Views(page.clone()));
                }
                Changed::Block(known, block) if *known == template => {
                    let shown = BlockId::stored(&fixed_id(page, block.as_str()));
                    found.push(Changed::Block(page.clone(), shown));
                }
                _ => {}
            }
        }
        Ok(found)
    }

    pub(crate) fn only_shown(&mut self, page: &PageId) -> Result<bool, Error> {
        if self.row_of(page)?.is_none() {
            return Ok(false);
        }
        self.page_doc(page)?;
        let loaded = &self.docs[&Document::Page(page.clone())];
        Ok(loaded.doc.pending_ops() == 0 && loaded.follows.shows.is_some())
    }

    fn template_part(
        &mut self,
        template: &PageId,
        page: &PageId,
        before: &Follows,
    ) -> Result<Part, Error> {
        let mut views = self.views(template, 0, usize::MAX)?;
        let mut names = Names::default();
        names.set(template.as_str(), page.as_str());
        for view in &views {
            names.set(view.id.as_str(), &fixed_id(page, view.id.as_str()));
            if copies_block(view) {
                names.set(view.block.as_str(), &fixed_id(page, view.block.as_str()));
            }
        }
        let named = |view: &View| entries_of(view, |id| names.of(id));
        let entries = views.iter().flat_map(named).collect();
        let doc = self.page_doc(template)?;
        let same = before
            .template
            .as_ref()
            .filter(|(known, _)| known == template);
        let changed = match same {
            Some((_, then)) if !then.is_empty() && doc.pending_ops() == 0 => {
                let now = doc.get_heads();
                changed_between(doc, then, &now)
            }
            _ => None,
        };
        let mut sorts = Vec::new();
        for view in &views {
            let entry = model::live(doc, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
            sorts.push(model::string(doc, &entry, SORT).unwrap_or_default());
        }
        let mut placed = BTreeMap::new();
        for (view, sort) in views.iter().zip(&sorts) {
            let at = as_placed(sort, view.id.as_str(), &sorts);
            if at != *sort {
                placed.insert(view.id.clone(), at);
            }
        }
        let tied = !placed.is_empty();
        let mut kept = Begun::new();
        if let Some(changed) = changed.filter(|_| !before.tied && !tied) {
            kept = before.begun();
            let is_kept = |view: &View| {
                ![view.id.as_str(), view.block.as_str()]
                    .iter()
                    .any(|id| changed.contains(*id))
                    && named(view).iter().all(|entry| kept.contains_key(entry))
            };
            views.retain(|view| !is_kept(view));
            for entry in views.iter().flat_map(named) {
                kept.remove(&entry);
            }
        }
        let mut doc = self.page_part(template, &views, Threads::LeftOut, &names, true)?;
        for (view, sort) in placed {
            let shown = names.of(view.as_str());
            let entry = model::live(&doc, VIEWS, &shown).ok_or(Error::NotFound)?;
            doc.put(&entry, SORT, sort)?;
        }
        Ok(Part {
            doc,
            entries,
            kept,
            tied,
        })
    }

    pub(crate) fn begin_shown(&mut self, page: &PageId) -> Result<Written, Error> {
        let document = Document::Page(page.clone());
        self.page_doc(page)?;
        let mut written = Written::default();
        let valued = match self.docs.get(&document) {
            Some(loaded) if loaded.follows.begins() => loaded.follows.valued.clone(),
            _ => return Ok(written),
        };
        let views = self.views(page, 0, usize::MAX)?;
        self.show_placed(&[(page.clone(), views)], &mut written)?;
        written.changed.retain(|change| match change {
            Changed::Block(on, block) if on == page => valued.contains(block),
            _ => true,
        });
        Ok(written)
    }

    pub(crate) fn begun_blocks(&mut self, page: &PageId) -> Result<Vec<BlockId>, Error> {
        let loaded = self.docs.get(&Document::Page(page.clone()));
        if !loaded.is_some_and(|loaded| loaded.follows.begins()) {
            return Ok(Vec::new());
        }
        let views = self.views(page, 0, usize::MAX)?.into_iter();
        Ok(views.filter(copies_block).map(|view| view.block).collect())
    }

    pub(crate) fn clear_shown(&mut self, page: &PageId) -> Result<(), Error> {
        self.page_doc(page)?;
        let document = Document::Page(page.clone());
        let loaded = &self.docs[&document];
        if loaded.chunks == 0 && loaded.follows.shows.is_some() {
            let follows = Follows {
                checked: loaded.follows.checked,
                template: loaded.follows.template.clone(),
                ..Follows::default()
            };
            let mut bare = self.begun_doc(&document)?;
            bare.follows = follows;
            self.docs.insert(document, bare);
            return Ok(());
        }
        let doc = self.page_doc(page)?;
        let views = Order::read(doc).window(0, usize::MAX);
        for (map, id) in views
            .iter()
            .flat_map(|view| entries_of(view, str::to_owned))
        {
            if let Some(entry) = model::live(doc, map, &id) {
                model::mark_deleted(doc, &entry)?;
            }
        }
        if let Some(loaded) = self.docs.get_mut(&document) {
            loaded.order = None;
        }
        Ok(())
    }

    pub(crate) fn expect_change(&mut self, page: &PageId, changed: &[Changed]) {
        let block = changed.iter().find_map(|change| match change {
            Changed::Block(on, block) if on == page => Some(block.to_string()),
            _ => None,
        });
        if let (Some(loaded), Some(block)) =
            (self.docs.get_mut(&Document::Page(page.clone())), block)
        {
            loaded.follows.differs.get_or_insert((BLOCKS, block));
        }
    }

    pub(crate) fn holds_own(&mut self, page: &PageId) -> Result<bool, Error> {
        self.page_doc(page)?;
        match self.docs.get_mut(&Document::Page(page.clone())) {
            Some(loaded) if !loaded.follows.seals.is_empty() => {
                Ok(!loaded.follows.is_as_sealed(&loaded.doc)?)
            }
            _ => self.holds_content(page),
        }
    }

    pub(crate) fn write_page_template(
        &mut self,
        table: &BlockId,
        template: Option<&PageId>,
    ) -> Result<Written, Error> {
        if let Some(template) = template {
            if self.template_of(template)?.as_ref() != Some(template) {
                return Err(refused(
                    "Only a template can be shown on the Pages of rows.",
                ));
            }
            let area = self.area_of(template)?;
            let above = model::page(self.doc(&Document::Area(area))?, template.as_str());
            let above = above.and_then(|entry| entry.parent);
            if let Some(outer) = self.template_above(above.as_ref())? {
                let own = self.table_template(table)?;
                if !self.encloses(&outer, own.as_ref())? {
                    return Err(Error::NotAllowed);
                }
            }
            if !self.is_shown_template(template)? {
                return Err(refused(OWN_TABLES));
            }
            if self.views(template, 0, MOST_BLOCKS + 1)?.len() > MOST_BLOCKS {
                return Err(refused(TOO_MANY));
            }
        }
        let doc = self.table_doc(table)?;
        if setting(doc, table).as_ref() == template {
            return Err(Error::NoChange);
        }
        match template {
            Some(template) => set(doc, table, template)?,
            None => doc.delete(database::entry(doc, table)?, SETTING)?,
        }
        let mut written = table_changed(table, None);
        written.changed.push(Changed::Templates);
        Ok(written)
    }
}
