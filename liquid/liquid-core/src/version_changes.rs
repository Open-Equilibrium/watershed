use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId};

use crate::calculation;
use crate::database::{self, Named};
use crate::model;
use crate::order::Order;
use crate::revision::HISTORY_BATCH;
use crate::revision_restore::{lost_views, views_in};
use crate::section;
use crate::store::Store;
use crate::version_order::{Placed, Unit, placed};
use crate::version_since::Since;
use crate::version_table::{self, ComparedTable, VersionCell, VersionRow};
use crate::version_text::{self, Piece, PieceChange};
use crate::{
    Action, ActionId, Actor, BlockId, BlockKind, Document, DraftChange, Error, Operation, PageId,
    Paragraph, Purge, TextMark, TextStyle, Version, VersionTable, View, ViewId, Workspace,
};

const LABEL: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionBefore {
    First,
    Deleted,
    Version(Version),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartChange {
    Same,
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedFrom {
    pub up: bool,
    pub below: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionParagraph {
    pub block: BlockId,
    pub style: TextStyle,
    pub indent: u8,
    pub pieces: Vec<Piece>,
    pub rewritten: bool,
    pub formulas: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionBlock {
    pub view: View,
    pub name: String,
    pub files: Vec<DraftChange>,
    pub table: Option<VersionTable>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PartShown {
    Paragraph(VersionParagraph),
    Block(VersionBlock),
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionPart {
    pub change: PartChange,
    pub moved: Option<MovedFrom>,
    pub joined: bool,
    pub view: ViewId,
    pub notes: Vec<String>,
    pub shown: PartShown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionChanges {
    pub before: VersionBefore,
    pub title: Vec<Piece>,
    pub titled_by: Option<Actor>,
    pub notes: Vec<String>,
    pub fields: Vec<VersionCell>,
    pub parts: Vec<VersionPart>,
    pub unchanged: Option<String>,
    pub named: Vec<(String, String)>,
}

pub(crate) struct PageThen {
    pub(crate) page: PageId,
    pub(crate) action: Action,
    pub(crate) doc: AutoCommit,
    pub(crate) heads: HashMap<Document, Vec<ChangeHash>>,
    pub(crate) views: Vec<View>,
    since: Since,
}

enum Held {
    Paragraph(Paragraph),
    Block,
}

struct Shown {
    view: usize,
    held: Held,
}

pub(crate) fn label(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(LABEL) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_owned(),
    }
}

fn content(paragraph: &Paragraph) -> Option<String> {
    let mut content = String::new();
    for run in &paragraph.runs {
        content.push_str(&run.text);
        for mark in &run.marks {
            if let TextMark::Value { formula, .. } = mark {
                content.push_str(formula);
            }
        }
    }
    (!content.trim().is_empty()).then_some(content)
}

fn units(views: &[View], mut read: impl FnMut(&View) -> Vec<Paragraph>) -> (Vec<Shown>, Vec<Unit>) {
    let (mut shown, mut units) = (Vec::new(), Vec::new());
    for (at, view) in views.iter().enumerate() {
        if view.kind != BlockKind::Section {
            shown.push(Shown {
                view: at,
                held: Held::Block,
            });
            units.push(Unit {
                id: Some(format!("view {}", view.id)),
                content: Some(format!("block {}", view.block)),
                is_text: false,
            });
            continue;
        }
        for paragraph in read(view) {
            units.push(Unit {
                id: Some(paragraph.id.to_string()).filter(|id| !id.is_empty()),
                content: content(&paragraph).map(|content| format!("text {content}")),
                is_text: true,
            });
            shown.push(Shown {
                view: at,
                held: Held::Paragraph(paragraph),
            });
        }
    }
    (shown, units)
}

pub(crate) fn blocks_added(then: &AutoCommit, now: &AutoCommit) -> usize {
    let old = Order::read(then).window(0, usize::MAX);
    let known: HashSet<&ViewId> = old.iter().map(|view| &view.id).collect();
    let mut new = Order::read(now).window(0, usize::MAX);
    new.retain(|view| !known.contains(&view.id));
    if new.is_empty() {
        return 0;
    }
    let read = |doc: &AutoCommit, view: &View| {
        model::section(doc, view.block.as_str()).unwrap_or_default()
    };
    let (_, old) = units(&old, |view| read(then, view));
    let ids: HashSet<&String> = old.iter().filter_map(|unit| unit.id.as_ref()).collect();
    let contents: HashSet<&String> = old
        .iter()
        .filter_map(|unit| unit.content.as_ref())
        .collect();
    let is_added = |view: &View| {
        let (_, units) = units(std::slice::from_ref(view), |view| read(now, view));
        let stood = |unit: &Unit| {
            unit.id.as_ref().is_some_and(|id| ids.contains(id))
                || unit
                    .content
                    .as_ref()
                    .is_some_and(|text| contents.contains(text))
        };
        let mut told = units.iter().filter(|unit| !unit.is_blank()).peekable();
        told.peek().is_some() && !told.any(stood)
    };
    new.iter().filter(|view| is_added(view)).count()
}

impl PageThen {
    fn formulas(&self) -> BTreeSet<String> {
        let sections = self.views.iter();
        let sections = sections.filter(|view| view.kind == BlockKind::Section);
        let texts = sections.filter_map(|view| {
            let text = self.text_of(view)?;
            section::value_runs(self.reader(&text), &text).ok()
        });
        texts.flatten().map(|run| run.formula).collect()
    }

    fn text_of(&self, view: &View) -> Option<ObjId> {
        self.since.section_object(&self.doc, view.block.as_str())
    }

    fn reader(&self, text: &ObjId) -> &AutoCommit {
        self.since.reader(&self.doc, text)
    }

    fn own_heads(&self) -> Option<&Vec<ChangeHash>> {
        self.heads.get(&Document::Page(self.page.clone()))
    }

    fn tables(&self) -> impl Iterator<Item = &BlockId> {
        let plain = |view: &&View| view.kind == BlockKind::Database && view.joined.is_none();
        self.views.iter().filter(plain).map(|view| &view.block)
    }
}

fn paragraph_notes(old: &Paragraph, new: &Paragraph, formatting: &[&str]) -> Vec<String> {
    let mut notes = Vec::new();
    match (old.style, new.style) {
        (was, now) if was == now => {}
        (TextStyle::Todo { .. }, TextStyle::Todo { done }) => notes.push(match done {
            true => "Checked".to_owned(),
            false => "Unchecked".to_owned(),
        }),
        (TextStyle::Toggle { .. }, TextStyle::Toggle { open }) => notes.push(match open {
            true => "Opened".to_owned(),
            false => "Closed".to_owned(),
        }),
        (was, now) => notes.push(format!("{} → {}", style_label(was), style_label(now))),
    }
    if old.indent != new.indent {
        notes.push("Indent".to_owned());
    }
    notes.extend(formatting.iter().map(|name| {
        let shown = match *name {
            "bold" => "Bold",
            "italic" => "Italic",
            "strike" => "Strikethrough",
            "code" => "Code",
            _ => "Link",
        };
        shown.to_owned()
    }));
    notes
}

fn style_label(style: TextStyle) -> String {
    match style {
        TextStyle::Paragraph => "Text".to_owned(),
        TextStyle::Heading(level) => format!("Heading {level}"),
        TextStyle::Bullet => "Bulleted list".to_owned(),
        TextStyle::Numbered => "Numbered list".to_owned(),
        TextStyle::Todo { .. } => "To-do list".to_owned(),
        TextStyle::Quote => "Quote".to_owned(),
        TextStyle::Toggle { .. } => "Toggle".to_owned(),
    }
}

fn paragraph_part(
    old: Option<&Paragraph>,
    new: Option<&Paragraph>,
) -> (PartChange, Vec<String>, VersionParagraph) {
    let runs = |of: Option<&Paragraph>| of.map_or_else(Vec::new, |of| of.runs.clone());
    let is_blank = new.is_some_and(|new| content(new).is_none());
    let compared = match is_blank {
        true => version_text::ComparedText::default(),
        false => version_text::compare(&runs(old), &runs(new)),
    };
    let notes = match (old, new) {
        (Some(old), Some(new)) => paragraph_notes(old, new, &compared.formatting),
        _ => Vec::new(),
    };
    let differs = compared
        .pieces
        .iter()
        .any(|piece| piece.change != PieceChange::Same);
    let change = match (old, new) {
        _ if is_blank => PartChange::Same,
        (None, _) => PartChange::Added,
        (_, None) => PartChange::Removed,
        _ if differs || !notes.is_empty() => PartChange::Changed,
        _ => PartChange::Same,
    };
    let shown = new.or(old);
    let paragraph = VersionParagraph {
        block: BlockId::stored(""),
        style: shown.map_or(TextStyle::Paragraph, |shown| shown.style),
        indent: shown.map_or(0, |shown| shown.indent),
        pieces: compared.pieces,
        rewritten: compared.rewritten,
        formulas: compared.formulas,
    };
    (change, notes, paragraph)
}

impl VersionChanges {
    fn tells_nothing(&self) -> bool {
        let same = |part: &VersionPart| part.change == PartChange::Same && part.moved.is_none();
        self.notes.is_empty()
            && self
                .title
                .iter()
                .all(|piece| piece.change == PieceChange::Same)
            && self.fields.iter().all(|cell| cell.before == cell.after)
            && self.parts.iter().all(same)
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn version_before(
        &mut self,
        page: &PageId,
        to: &Action,
    ) -> Result<VersionBefore, Error> {
        let purges = Operation::Purge {
            target: Purge::Page(page.clone()),
        };
        if to.operation == purges {
            return Ok(VersionBefore::Deleted);
        }
        let mut walk = self.walk_versions(page)?;
        walk.start_below(to);
        while !walk.ended() {
            let found = self.next_versions(&mut walk, HISTORY_BATCH)?;
            if let Some(version) = found.into_iter().next() {
                return Ok(VersionBefore::Version(version));
            }
        }
        Ok(match walk.was_purged() {
            true => VersionBefore::Deleted,
            false => VersionBefore::First,
        })
    }

    fn page_at(&mut self, page: &PageId, action: Action) -> Result<Option<PageThen>, Error> {
        let Some(doc) = self.page_then(page, &action)? else {
            return Ok(None);
        };
        let placed = views_in(Some(&doc));
        let documents = self.page_documents_at(page, &placed)?;
        let heads: HashMap<_, _> = self.heads_at(&documents, &action)?.into_iter().collect();
        let shown = Document::Page(page.clone());
        let own = heads.get(&shown).cloned().unwrap_or_default();
        let since = Since::of(self.doc(&shown)?, &own);
        let gone = self.gone_at(&placed)?;
        let lost = lost_views(&doc, &doc.clone().get_heads(), &gone);
        let mut views = Vec::new();
        for view in placed {
            let is_table = view.kind == BlockKind::Database && view.joined.is_none();
            if !lost.iter().any(|lost| lost == view.id.as_str())
                && (!is_table || self.sees_table(&view.block)?)
            {
                views.push(view);
            }
        }
        Ok(Some(PageThen {
            page: page.clone(),
            action,
            doc,
            heads,
            views,
            since,
        }))
    }

    pub(crate) fn sees_table(&mut self, table: &BlockId) -> Result<bool, Error> {
        let document = Document::Table(table.clone());
        Ok(self.table_name(table)?.is_some() && self.held(&document)?.is_some())
    }

    pub(crate) fn then(
        &mut self,
        document: &Document,
        then: &PageThen,
    ) -> Result<Option<AutoCommit>, Error> {
        let Some(heads) = then.heads.get(document) else {
            return Ok(None);
        };
        let doc = self.doc(document)?;
        if !model::has_all(doc, heads) {
            return Ok(None);
        }
        model::show_at(doc, heads, crate::root_map::names(document)).map(Some)
    }

    pub(crate) fn unseen_targets(
        &mut self,
        docs: &[&AutoCommit],
        table: &BlockId,
    ) -> Result<HashSet<BlockId>, Error> {
        let mut gone = HashSet::new();
        for doc in docs {
            for target in database::link_targets(doc, table)? {
                if !self.sees_table(&target)? {
                    gone.insert(target);
                }
            }
        }
        Ok(gone)
    }

    pub(crate) fn compared_table(
        &mut self,
        table: &BlockId,
        (old, new): (&PageThen, &PageThen),
    ) -> Result<Option<ComparedTable>, Error> {
        let document = Document::Table(table.clone());
        if old.heads.get(&document) == new.heads.get(&document) {
            return Ok(None);
        }
        let (Some(was), Some(now)) = (self.then(&document, old)?, self.then(&document, new)?)
        else {
            return Ok(None);
        };
        let gone = self.unseen_targets(&[&was, &now], table)?;
        match version_table::compare(table, (&was, &now), gone) {
            Err(Error::NotFound) => Ok(None),
            compared => compared.map(Some),
        }
    }

    pub(crate) fn table_rows(
        &mut self,
        compared: &ComparedTable,
        start: usize,
        limit: usize,
    ) -> Result<Vec<VersionRow>, Error> {
        compared.window(start, limit, &mut |table, row| {
            self.change_name(&Named::Row(table, row))
        })
    }

    pub fn version_rows(
        &mut self,
        page: &PageId,
        to: &ActionId,
        table: &BlockId,
    ) -> Result<Vec<VersionRow>, Error> {
        let action = self.target(to)?;
        let VersionBefore::Version(before) = self.version_before(page, &action)? else {
            return Ok(Vec::new());
        };
        let before = self.target(&before.after)?;
        let (Some(old), Some(new)) = (self.page_at(page, before)?, self.page_at(page, action)?)
        else {
            return Ok(Vec::new());
        };
        if ![&old, &new]
            .iter()
            .all(|then| then.tables().any(|known| known == table))
        {
            return Err(Error::NotFound);
        }
        match self.compared_table(table, (&old, &new))? {
            Some(compared) => self.table_rows(&compared, 0, usize::MAX),
            None => Ok(Vec::new()),
        }
    }

    pub fn version_changes(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<VersionChanges, Error> {
        let action = self.target(to)?;
        let before = self.version_before(page, &action)?;
        let mut changes = VersionChanges {
            before,
            title: Vec::new(),
            titled_by: None,
            notes: Vec::new(),
            fields: Vec::new(),
            parts: Vec::new(),
            unchanged: None,
            named: Vec::new(),
        };
        let new = self.page_at(page, action)?.ok_or(Error::Purged)?;
        let old = match &changes.before {
            VersionBefore::Version(version) => {
                let old = self.target(&version.after)?;
                let old = self.page_at(page, old)?;
                if old.is_none() {
                    changes.before = VersionBefore::Deleted;
                }
                old
            }
            VersionBefore::First | VersionBefore::Deleted => None,
        };
        let Some(old) = old else {
            changes.named = self.named_formulas(page, new.formulas());
            return Ok(changes);
        };
        self.compare_heads((&old, &new), &mut changes)?;
        self.compare_parts((&old, &new), &mut changes)?;
        let pieces = changes
            .parts
            .iter_mut()
            .filter_map(|part| match &mut part.shown {
                PartShown::Paragraph(paragraph) => Some(&mut paragraph.pieces),
                PartShown::Block(_) => None,
            });
        let marks = pieces.flatten().flat_map(|piece| &mut piece.marks);
        let mut marks: Vec<&mut TextMark> = marks.collect();
        self.at_one_look(|w| w.show_today(page, marks.iter_mut().map(|mark| &mut **mark)));
        let formulas = marks.iter().filter_map(|mark| mark.formula());
        let formulas = formulas.map(str::to_owned).collect();
        changes.named = self.named_formulas(page, formulas);
        if changes.tells_nothing() {
            let same_text = !changes.named.is_empty() && old.own_heads() != new.own_heads();
            changes.unchanged = Some(match same_text {
                true => "Only results of calculated values changed".to_owned(),
                false => "Nothing visible changed".to_owned(),
            });
        }
        Ok(changes)
    }

    fn named_formulas(
        &mut self,
        page: &PageId,
        formulas: BTreeSet<String>,
    ) -> Vec<(String, String)> {
        let named = formulas.into_iter().map(|formula| {
            let named = calculation::named(self, page, &formula);
            (formula, named)
        });
        named.collect()
    }

    fn compare_parts(
        &mut self,
        (old, new): (&PageThen, &PageThen),
        changes: &mut VersionChanges,
    ) -> Result<(), Error> {
        let mut standing: HashMap<ObjId, Vec<Paragraph>> = HashMap::new();
        let mut read = |then: &PageThen, view: &View| {
            let Some(text) = then.text_of(view) else {
                return Vec::new();
            };
            let stands = then.since.stands(&text);
            if let Some(known) = standing.get(&text).filter(|_| stands) {
                return known.clone();
            }
            let read = section::paragraphs(then.reader(&text), &text).unwrap_or_default();
            if stands {
                standing.insert(text, read.clone());
            }
            read
        };
        let (was, old_units) = units(&old.views, |view| read(old, view));
        let (now, new_units) = units(&new.views, |view| read(new, view));
        let mut told = HashSet::new();
        for Placed {
            old: from,
            new: at,
            moved,
            joined,
        } in placed(&old_units, &new_units)
        {
            let (was_shown, now_shown) = (from.map(|at| &was[at]), at.map(|at| &now[at]));
            let view_of = |then: &PageThen, shown: &Shown| then.views[shown.view].clone();
            let old_view = was_shown.map(|shown| view_of(old, shown));
            let new_view = now_shown.map(|shown| view_of(new, shown));
            let Some(view) = new_view.as_ref().or(old_view.as_ref()) else {
                continue;
            };
            let paragraph = |shown: Option<&'_ Shown>| match shown.map(|shown| &shown.held) {
                Some(Held::Paragraph(paragraph)) => Some(paragraph.clone()),
                _ => None,
            };
            let (change, notes, shown) = if view.kind == BlockKind::Section {
                let (was, now) = (paragraph(was_shown), paragraph(now_shown));
                let (change, notes, mut paragraph) = paragraph_part(was.as_ref(), now.as_ref());
                paragraph.block = view.block.clone();
                (change, notes, PartShown::Paragraph(paragraph))
            } else {
                let sides = (
                    old_view.as_ref().map(|view| (old, view)),
                    new_view.as_ref().map(|view| (new, view)),
                );
                let (change, notes, block) = self.compare_block(sides, &mut told)?;
                (change, notes, PartShown::Block(block))
            };
            let moved = match moved {
                Some(moved) => Some(MovedFrom {
                    up: moved.up,
                    below: match moved.below {
                        Some(above) => Some(self.label_of(old, &was[above])?),
                        None => None,
                    },
                }),
                None => None,
            };
            changes.parts.push(VersionPart {
                change,
                moved,
                joined,
                view: view.id.clone(),
                notes,
                shown,
            });
        }
        Ok(())
    }

    fn label_of(&mut self, then: &PageThen, shown: &Shown) -> Result<String, Error> {
        match &shown.held {
            Held::Paragraph(paragraph) => {
                let mut paragraph = paragraph.clone();
                let marks = paragraph.runs.iter_mut().flat_map(|run| &mut run.marks);
                self.at_one_look(|w| w.show_today(&then.page, marks));
                Ok(label(&paragraph.text()))
            }
            Held::Block => {
                let view = &then.views[shown.view];
                self.block_name(then, view)
            }
        }
    }
}
