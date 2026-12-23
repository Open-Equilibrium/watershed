use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ObjId, ROOT, ReadDoc};

use crate::database_query::civil_from_days;
use crate::markdown::{Item, Line};
use crate::model::{self, TEXT};
use crate::row_page::id_of;
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::workspace_index::removed;
use crate::{
    Actor, BlockId, Changed, CommentId, Created, Document, Error, Found, IndexEntry, IndexWrite,
    Mutation, PageId, RowId, TextStyle, database,
};

pub const MAX_COMMENT: usize = 10_000;
pub const MAX_COMMENTS: usize = 5_000;

pub(crate) const COMMENTS: &str = "comments";
const AUTHOR: &str = "author";
const AT: &str = "at";
const EDITED: &str = "edited";
const ANSWERS: &str = "answers";
const RESOLVED: &str = "resolved";
const CLOSED: &str = "/resolved";
const FOREIGN: &str = "Only who wrote a comment can change its text.";
const BLANK: &str = "A comment needs a text.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: CommentId,
    pub author: Actor,
    pub at: i64,
    pub text: String,
    pub edited: bool,
    pub answers: Option<CommentId>,
    pub resolved: bool,
}

pub(crate) fn begin(device: &ActorId, page: &PageId) -> Result<Loaded, Error> {
    Loaded::begin(
        device,
        crate::id::digest(&format!("{COMMENTS}/{page}")),
        |doc| model::create_maps(doc, &[COMMENTS]),
    )
}

fn flag(doc: &AutoCommit, entry: &ObjId, key: &str) -> bool {
    matches!(doc.get(entry, key), Ok(Some((value, _))) if value.as_bool() == Some(true))
}

pub(crate) fn is_resolved(doc: &AutoCommit, entry: &ObjId) -> bool {
    flag(doc, entry, RESOLVED)
}

fn read(doc: &AutoCommit, id: &str, entry: &ObjId) -> Option<Comment> {
    let at = doc.get(entry, AT).ok().flatten()?.0.as_i64()?;
    Some(Comment {
        id: CommentId::stored(id),
        author: serde_json::from_str(&model::string(doc, entry, AUTHOR)?).ok()?,
        at,
        text: model::string(doc, entry, TEXT)?,
        edited: flag(doc, entry, EDITED),
        answers: model::string(doc, entry, ANSWERS).map(|top| CommentId::stored(&top)),
        resolved: is_resolved(doc, entry),
    })
}

pub(crate) fn listed(doc: &AutoCommit) -> Vec<Comment> {
    let Some(map) = model::child(doc, &ROOT, COMMENTS) else {
        return Vec::new();
    };
    let mut all: Vec<Comment> = doc
        .map_range(&map, ..)
        .filter_map(|item| {
            let entry = model::live_in(doc, &map, &item.key)?;
            read(doc, &item.key, &entry)
        })
        .collect();
    all.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    let (tops, answers): (Vec<Comment>, Vec<Comment>) = all
        .into_iter()
        .partition(|comment| comment.answers.is_none());
    let mut below: HashMap<CommentId, Vec<Comment>> = HashMap::new();
    for answer in answers {
        if let Some(top) = &answer.answers {
            below.entry(top.clone()).or_default().push(answer);
        }
    }
    let mut listed = Vec::new();
    for top in tops {
        let answers = below.remove(&top.id).unwrap_or_default();
        let resolved = top.resolved;
        listed.push(top);
        listed.extend(
            answers
                .into_iter()
                .map(|answer| Comment { resolved, ..answer }),
        );
    }
    listed
}

pub(crate) fn sweep(doc: &mut AutoCommit) -> Result<bool, Error> {
    let shown: HashSet<String> = listed(doc)
        .iter()
        .map(|comment| comment.id.to_string())
        .collect();
    let Some(map) = model::child(doc, &ROOT, COMMENTS) else {
        return Ok(false);
    };
    for id in doc.keys(&map).collect::<Vec<_>>() {
        if !shown.contains(&id)
            && let Some(entry) = model::live_in(doc, &map, &id)
        {
            model::mark_deleted(doc, &entry)?;
        }
    }
    Ok(!shown.is_empty())
}

fn stamp(at: i64) -> String {
    let minutes = at.div_euclid(60_000);
    let (year, month, day) = civil_from_days(minutes.div_euclid(1_440));
    let minute = minutes.rem_euclid(1_440);
    let (hour, minute) = (minute / 60, minute % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

pub(crate) fn items(comments: &[Comment]) -> Vec<Item> {
    let line = |style, indent, text: String| {
        Item::Line(Line {
            style,
            indent,
            runs: vec![(text, Vec::new())],
        })
    };
    let heading = (!comments.is_empty()).then(|| line(TextStyle::Heading(2), 0, "Comments".into()));
    let said = comments.iter().map(|comment| {
        let top = comment.answers.is_none();
        let who = crate::actor_label(&comment.author);
        let state = if top && comment.resolved {
            ", resolved"
        } else {
            ""
        };
        let text = format!("{who}, {}{state}: {}", stamp(comment.at), comment.text);
        line(TextStyle::Bullet, u8::from(!top), text)
    });
    heading.into_iter().chain(said).collect()
}

#[derive(Default)]
pub(crate) struct Commented {
    pages: HashMap<String, PageId>,
    held: HashMap<PageId, BTreeSet<String>>,
}

impl Commented {
    fn put(&mut self, id: &str, page: &PageId) {
        self.take(id);
        self.pages.insert(id.to_string(), page.clone());
        self.held
            .entry(page.clone())
            .or_default()
            .insert(id.to_string());
    }

    fn take(&mut self, id: &str) {
        let Some(page) = self.pages.remove(id) else {
            return;
        };
        if let Some(held) = self.held.get_mut(&page) {
            held.remove(id);
            if held.is_empty() {
                self.held.remove(&page);
            }
        }
    }

    pub(crate) fn write(&mut self, writes: &[IndexWrite]) {
        for write in writes.iter().filter(|write| write.found == Found::Comment) {
            match write.entry.as_ref().and_then(|entry| entry.page.as_ref()) {
                Some(page) => self.put(&write.id, page),
                None => self.take(&write.id),
            }
        }
    }

    fn page_of(&self, comment: &CommentId) -> Option<&PageId> {
        let closed = || self.pages.get(&format!("{comment}{CLOSED}"));
        self.pages.get(comment.as_str()).or_else(closed)
    }

    fn on(&self, page: &PageId) -> impl Iterator<Item = &String> {
        self.held.get(page).into_iter().flatten()
    }

    fn open(&self, page: &PageId) -> usize {
        let open = |id: &&String| !id.ends_with(CLOSED);
        self.on(page).filter(open).count()
    }
}

pub(crate) fn id_of_entry(id: &str) -> &str {
    id.strip_suffix(CLOSED).unwrap_or(id)
}

fn checked(text: &str) -> Result<&str, Error> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::Refused(BLANK.into()));
    }
    if text.chars().count() > MAX_COMMENT {
        return Err(Error::TooLong);
    }
    Ok(text)
}

fn live(doc: &AutoCommit, comment: &CommentId) -> Result<(ObjId, Comment), Error> {
    let entry = model::live(doc, COMMENTS, comment.as_str()).ok_or(Error::NotFound)?;
    let read = read(doc, comment.as_str(), &entry).ok_or(Error::NotFound)?;
    Ok((entry, read))
}

fn thread(doc: &AutoCommit, comment: &CommentId) -> Result<(ObjId, Comment), Error> {
    let (entry, found) = live(doc, comment)?;
    match &found.answers {
        Some(top) => live(doc, top),
        None => Ok((entry, found)),
    }
}

impl<S: Store> Workspace<S> {
    pub fn comments(&mut self, page: &PageId) -> Result<Vec<Comment>, Error> {
        self.area_of(page)?;
        Ok(listed(self.doc(&Document::Comments(page.clone()))?))
    }

    pub fn comment(
        &mut self,
        page: &PageId,
        comment: &CommentId,
    ) -> Result<Option<Comment>, Error> {
        let document = Document::Comments(page.clone());
        self.visiting(document, |w| {
            let mut all = w.comments(page)?.into_iter();
            Ok(all.find(|said| said.id == *comment))
        })
    }

    pub fn open_comments(&mut self, page: &PageId) -> Result<usize, Error> {
        self.area_of(page)?;
        Ok(self.commented()?.open(page))
    }

    fn commented(&mut self) -> Result<&mut Commented, Error> {
        if self.commented.is_none() {
            let mut commented = Commented::default();
            for (id, page) in self.store.indexed_of(Found::Comment)? {
                if let Some(page) = page {
                    commented.put(&id, &page);
                }
            }
            self.commented = Some(commented);
        }
        Ok(self.commented.get_or_insert_default())
    }

    pub(crate) fn page_of_comment(&mut self, comment: &CommentId) -> Result<Option<PageId>, Error> {
        Ok(self.commented()?.page_of(comment).cloned())
    }

    pub(crate) fn count_comments(
        &mut self,
        table: &BlockId,
        rows: &mut [database::Row],
    ) -> Result<(), Error> {
        let commented = self.commented()?;
        if commented.held.is_empty() {
            return Ok(());
        }
        for row in rows {
            row.comments = commented.open(&id_of(table, &row.id));
        }
        Ok(())
    }

    pub(crate) fn uncommented(&mut self, page: &PageId) -> Result<Vec<IndexWrite>, Error> {
        let held = self.commented()?.on(page);
        Ok(held.map(|id| removed(Found::Comment, id)).collect())
    }

    pub(crate) fn uncommented_rows(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
    ) -> Result<Vec<IndexWrite>, Error> {
        if self.commented()?.held.is_empty() {
            return Ok(Vec::new());
        }
        let mut writes = Vec::new();
        for row in rows {
            writes.extend(self.uncommented(&id_of(table, row))?);
        }
        Ok(writes)
    }

    pub(crate) fn comment_writes(
        &mut self,
        page: &PageId,
        changed: Option<&CommentId>,
    ) -> Result<Vec<IndexWrite>, Error> {
        let document = Document::Comments(page.clone());
        if !self.docs.contains_key(&document) && !self.is_stored(&document)? {
            return self.uncommented(page);
        }
        let listed = self.visiting(document.clone(), |w| {
            Ok::<_, Error>(listed(w.doc(&document)?))
        })?;
        let held: BTreeSet<String> = self.commented()?.on(page).cloned().collect();
        let mut writes = Vec::new();
        let mut shown = HashSet::new();
        for comment in listed {
            let end = if comment.resolved { CLOSED } else { "" };
            let id = format!("{}{end}", comment.id);
            if changed.is_none() || changed == Some(&comment.id) || !held.contains(&id) {
                writes.push(IndexWrite {
                    found: Found::Comment,
                    id: id.clone(),
                    entry: Some(IndexEntry {
                        page: Some(page.clone()),
                        text: comment.text,
                    }),
                });
            }
            shown.insert(id);
        }
        let left = held.iter().filter(|id| !shown.contains(*id));
        writes.extend(left.map(|id| removed(Found::Comment, id)));
        Ok(writes)
    }

    pub(crate) fn row_comments(&mut self, table: &BlockId) -> Result<Vec<IndexWrite>, Error> {
        let mut writes = Vec::new();
        for row in self.table_index(table)?.1.row_ids() {
            writes.extend(self.comment_writes(&id_of(table, &row), None)?);
        }
        Ok(writes)
    }

    pub(crate) fn comments_changed(&mut self, page: &PageId) -> Result<Changed, Error> {
        let table = self.row_of(page)?.map(|(table, _)| table);
        Ok(Changed::Comments(page.clone(), table))
    }

    fn comments_written(&mut self, page: &PageId) -> Result<Written, Error> {
        let changed = self.comments_changed(page)?;
        Ok(Written::new(Document::Comments(page.clone()), changed))
    }

    pub(crate) fn write_add_comment(
        &mut self,
        page: &PageId,
        text: &str,
        answers: Option<&CommentId>,
        id: Option<&CommentId>,
    ) -> Result<Written, Error> {
        let text = checked(text)?;
        if let Some(id) = id
            && self.page_of_comment(id)?.is_some()
        {
            return Err(crate::id::taken());
        }
        let doc = self.doc(&Document::Comments(page.clone()))?;
        if listed(doc).len() >= MAX_COMMENTS {
            return Err(Error::TooMany);
        }
        let id = match id {
            Some(id) => id.clone(),
            None => CommentId::new()?,
        };
        let map = model::top(doc, COMMENTS)?;
        if model::child(doc, &map, id.as_str()).is_some() {
            return Err(crate::id::taken());
        }
        let top = answers.map(|answered| thread(doc, answered)).transpose()?;
        let mut fields = vec![(TEXT, text)];
        if let Some((entry, top)) = &top {
            fields.push((ANSWERS, top.id.as_str()));
            if top.resolved {
                doc.delete(entry, RESOLVED)?;
            }
        }
        model::insert_in(doc, &map, id.as_str(), &fields)?;
        let mut written = self.comments_written(page)?;
        written.created = Some(Created::Comment(id));
        Ok(written)
    }

    pub(crate) fn write_edit_comment(
        &mut self,
        page: &PageId,
        comment: &CommentId,
        text: &str,
    ) -> Result<Written, Error> {
        let text = checked(text)?;
        let doc = self.doc(&Document::Comments(page.clone()))?;
        let (entry, before) = live(doc, comment)?;
        if before.text == text {
            return Err(Error::NoChange);
        }
        doc.put(&entry, TEXT, text)?;
        doc.put(&entry, EDITED, true)?;
        self.comments_written(page)
    }

    pub(crate) fn write_resolve_comment(
        &mut self,
        page: &PageId,
        comment: &CommentId,
        resolved: bool,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Comments(page.clone()))?;
        let (entry, top) = thread(doc, comment)?;
        if top.resolved == resolved {
            return Err(Error::NoChange);
        }
        match resolved {
            true => doc.put(&entry, RESOLVED, true)?,
            false => doc.delete(&entry, RESOLVED)?,
        }
        self.comments_written(page)
    }

    pub(crate) fn write_delete_comment(
        &mut self,
        page: &PageId,
        comment: &CommentId,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Comments(page.clone()))?;
        live(doc, comment)?;
        for kept in listed(doc) {
            if kept.id == *comment || kept.answers.as_ref() == Some(comment) {
                let (entry, _) = live(doc, &kept.id)?;
                model::mark_deleted(doc, &entry)?;
            }
        }
        self.comments_written(page)
    }

    pub(crate) fn refuse_foreign_comment(
        &mut self,
        mutation: &Mutation,
        actor: &Actor,
    ) -> Result<(), Error> {
        let Mutation::EditComment { page, comment, .. } = mutation else {
            return Ok(());
        };
        let doc = self.doc(&Document::Comments(page.clone()))?;
        if live(doc, comment)?.1.author != *actor {
            return Err(Error::Refused(FOREIGN.into()));
        }
        Ok(())
    }

    pub(crate) fn stamp_comment(
        &mut self,
        mutation: &Mutation,
        created: Option<&Created>,
        actor: &Actor,
    ) -> Result<(), Error> {
        let (Mutation::AddComment { page, .. }, Some(Created::Comment(id))) = (mutation, created)
        else {
            return Ok(());
        };
        let author = serde_json::to_string(actor).map_err(|_| Error::WrongKind)?;
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let doc = self.doc(&Document::Comments(page.clone()))?;
        let newest = listed(doc).iter().map(|comment| comment.at).max();
        let at = (elapsed.as_millis() as i64).max(newest.map_or(0, |newest| newest + 1));
        let entry = model::live(doc, COMMENTS, id.as_str()).ok_or(Error::NotFound)?;
        doc.put(&entry, AUTHOR, author)?;
        doc.put(&entry, AT, at)?;
        Ok(())
    }
}
