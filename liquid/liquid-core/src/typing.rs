use std::collections::HashSet;
use std::time::{Duration, Instant};

use automerge::transaction::Transactable;
use serde::{Deserialize, Serialize};

use crate::role::{Protection, Scope};
use crate::section::SectionEdit;
use crate::store::{KeptKind, Store, Write};
use crate::workspace::{Loaded, Workspace, Written};
use crate::workspace_commit::{Stamp, Turn};
use crate::{
    Action, ActionId, Applied, AreaId, BlockId, Changed, Created, Document, Error, Left, Mutation,
    Operation, Origin, PageId, Permission, Request, TextMark, clock,
};

const REST_MS: i64 = 1_000;
const LONGEST_MS: i64 = 10_000;
const RETRY: Duration = Duration::from_secs(1);
const MOST_BYTES: usize = 4_096;
const DRAFT: &str = "section";
const RECOVERED: &str = "Recovered text";

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Typing {
    id: ActionId,
    pub(crate) page: PageId,
    block: BlockId,
    edits: Vec<SectionEdit>,
    pub(crate) began: i64,
    pub(crate) last: i64,
    #[serde(skip)]
    told: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Stands {
    area: AreaId,
    closed: bool,
}

#[derive(Debug)]
pub(crate) struct Held {
    why: Error,
    stands: Option<Stands>,
    tried: Instant,
    told: bool,
    refused: bool,
    put_off: HashSet<String>,
}

fn units(text: &str) -> usize {
    #[cfg(test)]
    crate::tests::worked(text.len());
    text.encode_utf16().count()
}

fn cut(text: &str, keep: usize) -> Option<usize> {
    let mut width = 0;
    for (at, letter) in text.char_indices() {
        if width >= keep {
            return (width == keep).then_some(at);
        }
        width += letter.len_utf16();
    }
    (width == keep).then_some(text.len())
}

fn caret(edit: &SectionEdit) -> Option<usize> {
    match edit {
        SectionEdit::Splice { at, insert, .. } => Some(at.saturating_add(units(insert))),
        SectionEdit::Insert { at, text, .. } => Some(at.saturating_add(units(text))),
        _ => None,
    }
}

fn touches(edit: &SectionEdit, caret: usize) -> bool {
    match edit {
        SectionEdit::Splice { at, delete, .. } => {
            *at == caret || at.checked_add(*delete) == Some(caret)
        }
        SectionEdit::Insert { at, .. } => *at == caret,
        _ => false,
    }
}

fn merge(last: &mut SectionEdit, end: Option<usize>, next: &SectionEdit) -> bool {
    use SectionEdit::{Insert, Splice};
    match (last, next) {
        (
            Splice { insert: text, .. },
            Splice {
                at,
                delete: 0,
                insert,
            },
        ) if !text.is_empty() && Some(*at) == end => text.push_str(insert),
        (
            Insert { text, marks, .. },
            Insert {
                at,
                text: insert,
                marks: same,
            },
        ) if !text.is_empty() && Some(*at) == end && marks == same => text.push_str(insert),
        (
            Splice {
                at: from,
                delete: gone,
                insert: text,
            },
            Splice { at, delete, insert },
        ) if text.is_empty() && insert.is_empty() => {
            if at != from && at.saturating_add(*delete) != *from {
                return false;
            }
            *from = *at;
            *gone = gone.saturating_add(*delete);
        }
        (
            Splice {
                at: from,
                insert: text,
                ..
            }
            | Insert { at: from, text, .. },
            Splice { at, delete, insert },
        ) if insert.is_empty() && Some(at.saturating_add(*delete)) == end && at > from => {
            match cut(text, at - *from) {
                Some(keep) => text.truncate(keep),
                None => return false,
            }
        }
        _ => return false,
    }
    true
}

impl Typing {
    fn of(request: &Request, now: i64) -> Result<Option<Self>, Error> {
        let Mutation::EditSection { page, block, edits } = &request.mutation else {
            return Ok(None);
        };
        let typed = |edit: &SectionEdit| match edit {
            SectionEdit::Insert { marks, .. } => !marks
                .iter()
                .any(|mark| matches!(mark, TextMark::Value { .. })),
            other => other.typing(),
        };
        if request.origin != Origin::Ui || edits.is_empty() || !edits.iter().all(typed) {
            return Ok(None);
        }
        let mut typing = Self {
            id: ActionId::new()?,
            page: page.clone(),
            block: block.clone(),
            edits: Vec::new(),
            began: now,
            last: now,
            told: true,
        };
        typing.add(edits);
        Ok(typing.fits().then_some(typing))
    }

    fn unread(draft: &str) -> Result<Self, Error> {
        let now = clock::now_ms();
        let text = SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: draft.to_owned(),
        };
        Ok(Self {
            id: ActionId::new()?,
            page: PageId::stored(""),
            block: BlockId::stored(""),
            edits: vec![text],
            began: now,
            last: now,
            told: false,
        })
    }

    fn add(&mut self, edits: &[SectionEdit]) {
        let mut end = self.edits.last().and_then(caret);
        for edit in edits {
            let last = self.edits.last_mut();
            if !last.is_some_and(|last| merge(last, end, edit)) {
                self.edits.push(edit.clone());
            }
            end = caret(edit);
        }
    }

    fn fits(&self) -> bool {
        self.draft().len() <= MOST_BYTES
    }

    fn draft(&self) -> String {
        serde_json::to_string(self).expect("a serializable draft")
    }

    fn joined(&self, next: &Self, edits: &[SectionEdit]) -> Option<Self> {
        let rested = next.last - self.last;
        if (&self.page, &self.block) != (&next.page, &next.block)
            || !(0..=REST_MS).contains(&rested)
            || next.last - self.began >= LONGEST_MS
        {
            return None;
        }
        let mut joined = self.clone();
        joined.last = next.last;
        let mut end = joined.edits.last().and_then(caret);
        for edit in edits {
            if !touches(edit, end?) {
                return None;
            }
            end = caret(edit);
        }
        joined.add(edits);
        joined.fits().then_some(joined)
    }

    fn text(&self) -> String {
        let mut own: Vec<(usize, u16)> = Vec::new();
        for edit in &self.edits {
            let (at, delete, insert) = match edit {
                SectionEdit::Splice { at, delete, insert } => (*at, *delete, insert),
                SectionEdit::Insert { at, text, .. } => (*at, 0, text),
                _ => continue,
            };
            let end = at.saturating_add(delete);
            let added = units(insert);
            own.retain(|(place, _)| !(at..end).contains(place));
            for (place, _) in &mut own {
                if *place >= end {
                    *place = *place - delete + added;
                }
            }
            own.extend((at..).zip(insert.encode_utf16()));
            own.sort_unstable_by_key(|(place, _)| *place);
        }
        let units: Vec<u16> = own.into_iter().map(|(_, unit)| unit).collect();
        String::from_utf16_lossy(&units)
    }
}

fn keep(value: Option<String>) -> Write {
    Write::Keep {
        kind: KeptKind::Typing,
        id: DRAFT.into(),
        value,
    }
}

impl<S: Store> Workspace<S> {
    pub fn type_into(&mut self, request: Request) -> Result<Applied, Error> {
        self.type_at(request, clock::now_ms())
    }

    pub(crate) fn type_at(&mut self, request: Request, now: i64) -> Result<Applied, Error> {
        let permission = self.authority(&request.actor)?;
        let next = Typing::of(&request, now)?.filter(|_| permission == Permission::Owner);
        let Mutation::EditSection { edits, .. } = &request.mutation else {
            return self.apply_apart(request);
        };
        let Some(next) = next else {
            return self.apply_apart(request);
        };
        let joined = self
            .typing
            .as_ref()
            .filter(|_| self.held.is_none())
            .and_then(|open| open.joined(&next, edits));
        let mut kept = false;
        let typing = match joined {
            Some(joined) => joined,
            None => {
                kept = self.held.is_none()
                    && matches!(self.follows(&next, &request.mutation), Ok(true));
                if let Err(why) = self.end_typing(kept.then_some(&next)) {
                    return match &self.typing {
                        Some(open) if open.page != next.page => self.apply(request),
                        _ => Err(why),
                    };
                }
                if !kept {
                    self.admit(&request.mutation)?;
                    if !self.takes_typing(&next.page)? {
                        return self.apply(request);
                    }
                }
                next
            }
        };
        let written = self.write_key(&typing, edits).and_then(|()| match kept {
            true => Ok(()),
            false => self.store.migrate(&[keep(Some(typing.draft()))]),
        });
        if let Err(error) = written {
            self.untype(&typing.page);
            if kept {
                self.store.migrate(&[keep(None)])?;
            }
            if let Some(open) = &self.typing {
                let (page, block, edits) =
                    (open.page.clone(), open.block.clone(), open.edits.clone());
                if let Err(error) = self.write_edit_section(&page, &block, &edits) {
                    self.hold(error, None);
                }
            }
            return Err(error);
        }
        let changed = vec![Changed::Block(typing.page.clone(), typing.block.clone())];
        let action = typing.id.clone();
        self.typing = Some(typing);
        Ok(Applied {
            action,
            created: None,
            changed,
            ran: Vec::new(),
            left: Left::default(),
        })
    }

    fn apply_apart(&mut self, request: Request) -> Result<Applied, Error> {
        let _ = self.end_typing(None);
        self.apply(request)
    }

    fn takes_typing(&mut self, page: &PageId) -> Result<bool, Error> {
        self.page_doc(page)?;
        let typed = self.typing.as_ref().is_some_and(|open| open.page == *page);
        let loaded = self.docs.get(&Document::Page(page.clone()));
        let room = self.page_bytes.saturating_sub(8 * MOST_BYTES);
        Ok(loaded.is_some_and(|loaded| {
            let own = loaded.follows.shows.is_none();
            own && (typed || loaded.rests()) && loaded.bytes <= room
        }))
    }

    fn follows(&mut self, next: &Typing, mutation: &Mutation) -> Result<bool, Error> {
        let Some(open) = &self.typing else {
            return Ok(false);
        };
        let elsewhere = open.page != next.page;
        self.admit(mutation)?;
        if !self.takes_typing(&next.page)? {
            return Ok(false);
        }
        let written = self.write_key(next, &next.edits);
        if elsewhere {
            self.untype(&next.page);
        }
        written.map(|()| true)
    }

    fn write_key(&mut self, typing: &Typing, edits: &[SectionEdit]) -> Result<(), Error> {
        let before = self.page_doc(&typing.page)?.pending_ops();
        self.write_edit_section(&typing.page, &typing.block, edits)?;
        if self.page_doc(&typing.page)?.pending_ops() == before {
            return Err(Error::NoChange);
        }
        Ok(())
    }

    fn untype(&mut self, page: &PageId) {
        if let Some(loaded) = self.docs.get_mut(&Document::Page(page.clone())) {
            loaded.doc.rollback();
        }
    }

    pub fn typing_rests_in(&self) -> Option<Duration> {
        let open = self.typing.as_ref().filter(|_| self.held.is_none())?;
        let now = clock::now_ms();
        if now < open.last {
            return Some(Duration::ZERO);
        }
        let until = (open.last + REST_MS).min(open.began + LONGEST_MS);
        Some(Duration::from_millis((until - now).max(0).unsigned_abs()))
    }

    pub fn typing_held(&self) -> Option<&Error> {
        self.held.as_ref().map(|held| &held.why)
    }

    pub fn typing_may_end(&self) -> bool {
        let waits = |held: &Held| held.tried.elapsed() < RETRY;
        !self.held.as_ref().is_some_and(waits)
    }

    pub fn tell_held(&mut self) -> Option<Error> {
        let held = self.held.as_mut()?;
        (!std::mem::replace(&mut held.told, true)).then(|| held.why.clone())
    }

    pub fn tell_not_cleaned(&mut self) -> Option<Error> {
        self.not_cleaned.take()
    }

    pub(crate) fn not_held(&self) -> Result<(), Error> {
        self.typing_held().map_or(Ok(()), |why| Err(why.clone()))
    }

    pub fn take_ended(&mut self) -> Vec<Changed> {
        std::mem::take(&mut self.ended)
    }

    pub fn finish_typing(&mut self) -> Result<(), Error> {
        self.end_typing(None)
    }

    pub(crate) fn resume_typing(&mut self, prepare: impl FnOnce(&mut Self) -> Result<(), Error>) {
        self.hold(Error::NotFound, None);
        let failed = self.take_ended();
        if self.end_typing(None).is_err() {
            self.ended.extend(failed);
        }
        let open = self.typing.take();
        if let Some(open) = &open {
            self.close_page(&open.page);
        }
        let _ = self.scanning(prepare);
        if let Some(open) = &open {
            self.close_page(&open.page);
        }
        self.typing = open;
    }

    fn end_typing(&mut self, next: Option<&Typing>) -> Result<(), Error> {
        let held = self.held.take();
        let unread = held.is_some() && self.typing.is_none();
        if unread {
            match self.read_draft() {
                Ok(draft) => self.typing = draft,
                Err(error) => return Err(self.hold(error, held)),
            }
        }
        if let Some(typing) = self.typing.take() {
            if held.is_some() {
                self.close_page(&typing.page);
            }
            if let Err(error) = self.record_typing(&typing, next, held.is_some()) {
                if unread {
                    let shown = Changed::Block(typing.page.clone(), typing.block.clone());
                    self.ended.push(shown);
                }
                self.typing = Some(typing);
                return Err(self.hold(error, held));
            }
        }
        if held.is_some_and(|held| !held.put_off.is_empty()) {
            self.ended.push(Changed::Asks);
        }
        Ok(())
    }

    fn hold(&mut self, error: Error, earlier: Option<Held>) -> Error {
        let page = self.typing.as_ref().map(|open| open.page.clone());
        let stands = page.and_then(|page| {
            self.close_page(&page);
            self.stands(&page)
        });
        if earlier.is_none() {
            self.ended.push(Changed::Workspace);
        }
        self.held = Some(Held {
            why: error.clone(),
            stands,
            tried: Instant::now(),
            told: earlier.as_ref().is_some_and(|held| held.told),
            refused: false,
            put_off: earlier.map(|held| held.put_off).unwrap_or_default(),
        });
        error
    }

    fn stands(&mut self, page: &PageId) -> Option<Stands> {
        let area = self.area_of(page).ok()?;
        let closed = self.is_closed(page).ok()?;
        Some(Stands { area, closed })
    }

    pub(crate) fn waits_for_draft(&self, page: &PageId) -> bool {
        let open = self.typing.as_ref();
        self.held.is_some() && open.is_none_or(|open| open.page == *page)
    }

    pub(crate) fn puts_off(&self, work: &str) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| held.put_off.contains(work))
    }

    pub(crate) fn unless_refused<T>(
        &mut self,
        work: &str,
        act: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        if let Some(held) = &mut self.held {
            held.refused = false;
        }
        let done = act(self);
        match &mut self.held {
            Some(held) if done.is_err() && held.refused => {
                held.put_off.insert(work.to_owned());
                Ok(None)
            }
            _ => done.map(Some),
        }
    }

    pub(crate) fn refused_by_draft<'a>(
        &mut self,
        operation: &Operation,
        documents: impl Iterator<Item = &'a Document>,
    ) -> Option<Error> {
        let why = self.touches_draft(operation, documents)?;
        if let Some(held) = &mut self.held {
            held.refused = true;
        }
        Some(why)
    }

    fn touches_draft<'a>(
        &mut self,
        operation: &Operation,
        mut documents: impl Iterator<Item = &'a Document>,
    ) -> Option<Error> {
        let held = self.held.as_ref()?;
        let Some(open) = &self.typing else {
            let of_a_page = |one: &Document| matches!(one, Document::Page(_));
            return documents.any(of_a_page).then(|| held.why.clone());
        };
        let (why, stood, page) = (held.why.clone(), held.stands.clone(), open.page.clone());
        let document = Document::Page(page.clone());
        let moved = matches!(operation, Operation::Mutation(Mutation::MovePage { page: moved, .. }) if *moved == page);
        let touched = moved || documents.any(|one| *one == document);
        (touched || self.stands(&page) != stood).then_some(why)
    }

    fn read_draft(&mut self) -> Result<Option<Typing>, Error> {
        let draft = self.store.kept(KeptKind::Typing, DRAFT)?;
        let read = |draft: String| match serde_json::from_str(&draft) {
            Ok(typing) => Ok(typing),
            Err(_) => Typing::unread(&draft),
        };
        draft.map(read).transpose()
    }

    pub(crate) fn show_draft(&mut self, document: &Document) {
        let open = self.typing.as_ref().filter(|_| self.held.is_some());
        let Some(open) = open.filter(|open| *document == Document::Page(open.page.clone())) else {
            return;
        };
        let (page, block, edits) = (open.page.clone(), open.block.clone(), open.edits.clone());
        if self.write_edit_section(&page, &block, &edits).is_err() {
            self.untype(&page);
        } else if let Some(loaded) = self.docs.get_mut(document) {
            loaded.doc.commit();
        }
    }

    fn record_typing(
        &mut self,
        typing: &Typing,
        next: Option<&Typing>,
        held: bool,
    ) -> Result<(), Error> {
        self.untype(&typing.page);
        let overtaken = held
            && self
                .store
                .history(None, 1)?
                .iter()
                .any(|newest| newest.at > typing.last);
        let next = next.map(Typing::draft);
        self.pending.push(keep(next.clone()));
        let turn = Turn {
            actor: crate::Actor::Person(self.owner().clone()),
            origin: Origin::Ui,
            permission: Permission::Owner,
            approver: None,
            mutation: Mutation::EditSection {
                page: typing.page.clone(),
                block: typing.block.clone(),
                edits: typing.edits.clone(),
            },
            prelude: Written::default(),
        };
        let stamp = Stamp {
            id: typing.id.clone(),
            began: typing.began,
            at: if overtaken {
                clock::now_ms()
            } else {
                typing.last
            },
        };
        match self.commit_with(turn, Some(stamp), |_, _| Ok(())) {
            Ok(applied) => {
                let told = Changed::Block(typing.page.clone(), typing.block.clone());
                let mut changed = applied.changed;
                if typing.told {
                    changed.retain(|one| *one != told);
                }
                self.ended.extend(changed);
                Ok(())
            }
            Err(error) => {
                self.rollback();
                match error {
                    Error::Storage(_) | Error::Random => Err(error),
                    _ => self.recover(typing, next),
                }
            }
        }
    }

    fn recover(&mut self, typing: &Typing, next: Option<String>) -> Result<(), Error> {
        let text = typing.text();
        if text.is_empty() {
            return self.store.migrate(&[keep(next)]);
        }
        let recovered =
            self.write_recovered(&typing.page, &text)
                .and_then(|(mutation, mut written)| {
                    let Some(Created::Page(page)) = &written.created else {
                        return Err(Error::NotFound);
                    };
                    let mut index = self.index_writes(&mutation, &written, None)?;
                    index.extend(self.page_text(page)?);
                    self.pending.push(keep(next));
                    let action = Action {
                        id: ActionId::new()?,
                        actor: crate::Actor::Person(self.owner().clone()),
                        origin: Origin::Ui,
                        permission: Permission::Owner,
                        operation: Operation::Mutation(mutation),
                        changes: Vec::new(),
                        heads: Vec::new(),
                        at: 0,
                        began: None,
                        approver: None,
                        quiet: false,
                    };
                    let changed = &mut written.changed;
                    self.record(action, &written.touched, Vec::new(), index, changed)?;
                    Ok(written.changed)
                });
        match recovered {
            Ok(changed) => {
                self.ended.extend(changed);
                Ok(())
            }
            Err(error) => {
                self.rollback();
                Err(error)
            }
        }
    }

    fn write_recovered(&mut self, from: &PageId, text: &str) -> Result<(Mutation, Written), Error> {
        let mut written = Written::default();
        let (area, held) = match self.rights_of(from) {
            Ok(Some(rights)) => rights,
            Err(Error::Storage(error)) => return Err(Error::Storage(error)),
            _ => {
                let area = AreaId::new()?;
                written.absorb(self.write_create_area(RECOVERED, Some(&area))?);
                self.begin(&mut written);
                (area, Protection::owner_only())
            }
        };
        let page = PageId::new()?;
        written.absorb(self.write_create_page(&area, None, RECOVERED, Some(&page))?);
        self.begin(&mut written);
        let scope = Scope::Page(page.clone());
        let rights = self.protect_as(&scope, &held);
        written.absorb(rights.or_else(|_| self.set_protected(&scope, true))?);
        written.touched.push(Document::Workspace);
        written.absorb(self.write_add_section(&page, None, text, None)?);
        written.touched.push(Document::Page(page.clone()));
        written.created = Some(Created::Page(page.clone()));
        let mutation = Mutation::CreatePage {
            id: Some(page),
            area,
            parent: None,
            title: RECOVERED.to_owned(),
            table: None,
        };
        Ok((mutation, written))
    }

    fn rights_of(&mut self, page: &PageId) -> Result<Option<(AreaId, Protection)>, Error> {
        let area = self.area_of(page)?;
        if !self.areas()?.iter().any(|one| one.id == area) {
            return Ok(None);
        }
        let held = match self.table_of_row_page(page)? {
            Some(table) => self.table_protection(&table)?,
            None => self.page_protection(&area, page)?,
        };
        Ok(Some((area, held)))
    }

    fn begin(&mut self, written: &mut Written) {
        for (document, doc) in written.new.drain(..) {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
    }
}
