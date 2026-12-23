use std::time::Duration;

use automerge::transaction::Transactable;
use serde::{Deserialize, Serialize};

use crate::section::SectionEdit;
use crate::store::{KeptKind, Store, Write};
use crate::workspace::{Workspace, Written};
use crate::workspace_commit::{Stamp, Turn};
use crate::{
    ActionId, Applied, BlockId, Changed, Created, Document, Error, Left, Mutation, Origin, PageId,
    Permission, Request, TextMark, clock,
};

const REST_MS: i64 = 1_000;
const LONGEST_MS: i64 = 10_000;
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
    failed: bool,
}

fn units(text: &str) -> usize {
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

fn merge(last: &mut SectionEdit, next: &SectionEdit) -> bool {
    use SectionEdit::{Insert, Splice};
    let end = caret(last);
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
            failed: false,
        };
        for edit in edits {
            typing.add(edit);
        }
        Ok(typing.fits().then_some(typing))
    }

    fn add(&mut self, edit: &SectionEdit) {
        if !self.edits.last_mut().is_some_and(|last| merge(last, edit)) {
            self.edits.push(edit.clone());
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
        if self.failed
            || (&self.page, &self.block) != (&next.page, &next.block)
            || !(0..=REST_MS).contains(&rested)
            || next.last - self.began >= LONGEST_MS
        {
            return None;
        }
        let mut joined = self.clone();
        joined.last = next.last;
        for edit in edits {
            let end = joined.edits.last().and_then(caret)?;
            if !touches(edit, end) {
                return None;
            }
            joined.add(edit);
        }
        joined.fits().then_some(joined)
    }

    fn text(&self) -> String {
        let inserted = |edit: &SectionEdit| match edit {
            SectionEdit::Splice { insert, .. } => insert.clone(),
            SectionEdit::Insert { text, .. } => text.clone(),
            _ => String::new(),
        };
        self.edits.iter().map(inserted).collect()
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
            .and_then(|open| open.joined(&next, edits));
        let mut changed = Vec::new();
        let typing = match joined {
            Some(joined) => joined,
            None => {
                changed = self.finish_typing()?;
                self.admit(&request.mutation)?;
                if !self.takes_typing(&next.page)? {
                    let mut applied = self.apply(request)?;
                    applied.changed.extend(changed);
                    return Ok(applied);
                }
                next
            }
        };
        if let Err(error) = self.write_key(&typing, edits) {
            self.untype(&typing.page);
            if let Some(mut open) = self.typing.take_if(|open| !open.failed) {
                let again = self.write_edit_section(&open.page, &open.block, &open.edits);
                open.failed = again.is_err();
                self.typing = Some(open);
            }
            return Err(error);
        }
        changed.push(Changed::Block(typing.page.clone(), typing.block.clone()));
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
        let changed = self.finish_typing()?;
        let mut applied = self.apply(request)?;
        applied.changed.extend(changed);
        Ok(applied)
    }

    fn takes_typing(&mut self, page: &PageId) -> Result<bool, Error> {
        self.page_doc(page)?;
        let loaded = self.docs.get(&Document::Page(page.clone()));
        let room = self.page_bytes.saturating_sub(4 * MOST_BYTES);
        Ok(loaded.is_some_and(|loaded| loaded.rests() && loaded.bytes <= room))
    }

    fn write_key(&mut self, typing: &Typing, edits: &[SectionEdit]) -> Result<(), Error> {
        let before = self.page_doc(&typing.page)?.pending_ops();
        self.write_edit_section(&typing.page, &typing.block, edits)?;
        if self.page_doc(&typing.page)?.pending_ops() == before {
            return Err(Error::NoChange);
        }
        self.store.migrate(&[keep(Some(typing.draft()))])
    }

    fn untype(&mut self, page: &PageId) {
        if let Some(loaded) = self.docs.get_mut(&Document::Page(page.clone())) {
            loaded.doc.rollback();
        }
    }

    pub fn typing_rests_in(&self) -> Option<Duration> {
        let open = self.typing.as_ref().filter(|open| !open.failed)?;
        let until = (open.last + REST_MS).min(open.began + LONGEST_MS);
        let left = (until - clock::now_ms()).clamp(0, REST_MS);
        Some(Duration::from_millis(left.unsigned_abs()))
    }

    pub fn finish_typing(&mut self) -> Result<Vec<Changed>, Error> {
        let Some(mut typing) = self.typing.take() else {
            return Ok(Vec::new());
        };
        self.record_typing(&typing).inspect_err(|_| {
            typing.failed = true;
            self.typing = Some(typing);
        })
    }

    fn record_typing(&mut self, typing: &Typing) -> Result<Vec<Changed>, Error> {
        self.untype(&typing.page);
        self.pending.push(keep(None));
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
            at: typing.last,
        };
        match self.commit_stamped(turn, Some(stamp)) {
            Ok(applied) => {
                let told = Changed::Block(typing.page.clone(), typing.block.clone());
                let mut changed = applied.changed;
                if let Some(at) = changed.iter().position(|one| *one == told) {
                    changed.remove(at);
                }
                Ok(changed)
            }
            Err(error) => {
                self.pending.clear();
                match error {
                    Error::Storage(_) if self.page_doc(&typing.page).is_ok() => Err(error),
                    _ => self.recover(&typing.text()),
                }
            }
        }
    }

    fn recover(&mut self, text: &str) -> Result<Vec<Changed>, Error> {
        if text.is_empty() {
            self.store.migrate(&[keep(None)])?;
            return Ok(Vec::new());
        }
        let mut changed = Vec::new();
        let mut done = |w: &mut Self, mutation| {
            let applied = w.apply(Request {
                actor: crate::Actor::Person(w.owner().clone()),
                origin: Origin::Ui,
                mutation,
            })?;
            changed.extend(applied.changed);
            applied.created.ok_or(Error::NotFound)
        };
        let name = || RECOVERED.to_owned();
        let area = match self.areas()?.into_iter().next() {
            Some(area) => area.id,
            None => match done(
                self,
                Mutation::CreateArea {
                    id: None,
                    name: name(),
                },
            )? {
                Created::Area(area) => area,
                _ => return Err(Error::NotFound),
            },
        };
        let page = Mutation::CreatePage {
            id: None,
            area,
            parent: None,
            title: name(),
            table: None,
        };
        let Created::Page(page) = done(self, page)? else {
            return Err(Error::NotFound);
        };
        self.pending.push(keep(None));
        let section = Mutation::AddSection {
            id: None,
            page,
            after: None,
            text: text.to_owned(),
        };
        let added = done(self, section);
        self.pending.clear();
        added?;
        Ok(changed)
    }

    pub(crate) fn resume_typing(&mut self) -> Result<(), Error> {
        let Some(draft) = self.store.kept(KeptKind::Typing, DRAFT)? else {
            return Ok(());
        };
        match serde_json::from_str::<Typing>(&draft) {
            Ok(mut typing) => {
                typing.failed = true;
                self.typing = Some(typing);
                self.finish_typing().map(drop)
            }
            Err(_) => self.recover(&draft).map(drop),
        }
    }
}
