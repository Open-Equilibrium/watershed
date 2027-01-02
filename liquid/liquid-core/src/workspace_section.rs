use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, Span};

use crate::markdown::{self, Item, Line};
use crate::model::{self, BLOCKS, KIND, LANGUAGE, TEXT, TILE, VIEWS};
use crate::order::Order;
use crate::section::{self, Gap, SectionEdit};
use crate::section_value;
use crate::store::Store;
use crate::value_link;
use crate::workspace::{Workspace, Written};
use crate::workspace_page::add_view;
use crate::{
    BlockId, BlockKind, Changed, Created, Error, PageId, TextMark, TextStyle, View, ViewId,
    calculation,
};

const SECTION: (BlockKind, &str) = (BlockKind::Section, "section");

fn text_of(doc: &AutoCommit, block: &BlockId) -> Result<ObjId, Error> {
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Section).ok_or(Error::NotFound)?;
    section::content(doc, &entry)
}

fn shown_section(order: &Order, view: &ViewId) -> Result<View, Error> {
    let shown = order.view(view).ok_or(Error::NotFound)?;
    if shown.kind != BlockKind::Section {
        return Err(Error::WrongKind);
    }
    Ok(shown.clone())
}

fn new_block(
    doc: &mut AutoCommit,
    order: &mut Order,
    after: Option<&ViewId>,
    kind: (BlockKind, &str),
    requested: Option<&ViewId>,
) -> Result<(BlockId, ViewId, ObjId), Error> {
    let block = BlockId::new()?;
    let entry = model::insert(doc, BLOCKS, block.as_str(), &[(KIND, kind.1)])?;
    let text = section::create(doc, &entry)?;
    let sort = order.key_after(after)?;
    let view = add_view(doc, order, sort, &block, kind.0, requested)?;
    Ok((block, view, text))
}

fn set_tile(
    doc: &mut AutoCommit,
    order: &mut Order,
    view: &ViewId,
    tile: Option<crate::Tile>,
) -> Result<(), Error> {
    if let Some(tile) = tile {
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        let json = serde_json::to_string(&tile).map_err(|_| Error::WrongKind)?;
        doc.put(&entry, TILE, json)?;
        order.set_tile(view, Some(tile));
    }
    Ok(())
}

fn remove(doc: &mut AutoCommit, order: &mut Order, view: &View) -> Result<(), Error> {
    let entry = model::live(doc, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
    model::mark_deleted(doc, &entry)?;
    if !order.shows(&view.block, &view.id)
        && let Some(block) = model::live(doc, BLOCKS, view.block.as_str())
    {
        model::mark_deleted(doc, &block)?;
    }
    order.remove(&view.id);
    Ok(())
}

fn cut(doc: &mut AutoCommit, text: &ObjId, from: usize) -> Result<(), Error> {
    let length = doc.length(text);
    let delete = isize::try_from(length - from).map_err(|_| Error::OutOfRange)?;
    doc.splice_text(text, from, delete, "")?;
    Ok(())
}

pub(crate) fn join(
    doc: &mut AutoCommit,
    order: &mut Order,
    upper: &View,
    lower: &View,
) -> Result<(), Error> {
    let from = text_of(doc, &lower.block)?;
    let to = text_of(doc, &upper.block)?;
    let length = doc.length(&from);
    section::copy(doc, &from, (0, length), &to)?;
    remove(doc, order, lower)
}

pub(crate) fn joinable(order: &Order, upper: &ViewId) -> Option<(View, View)> {
    let above = order.view(upper)?;
    let below = order.below(upper)?;
    (above.kind == BlockKind::Section
        && below.kind == BlockKind::Section
        && above.tile == below.tile)
        .then(|| (above.clone(), below.clone()))
}

fn changed(page: &PageId, blocks: &[&BlockId]) -> Written {
    let mut written = Written::views(page);
    for block in blocks {
        written
            .changed
            .push(Changed::Block(page.clone(), (*block).clone()));
    }
    written
}

impl<S: Store> Workspace<S> {
    pub(crate) fn text_block(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        language: Option<&str>,
        content: &str,
    ) -> Result<(BlockId, ViewId), Error> {
        let (doc, order) = self.page(page)?;
        let kind = match language {
            Some(_) => (BlockKind::Code, "code"),
            None => (BlockKind::Math, "math"),
        };
        let (block, view, text) = new_block(doc, order, after, kind, None)?;
        doc.splice_text(&text, 0, 0, content)?;
        if let Some(language) = language.filter(|language| !language.is_empty()) {
            let entry = model::live(doc, BLOCKS, block.as_str()).ok_or(Error::NotFound)?;
            doc.put(&entry, LANGUAGE, language)?;
        }
        Ok((block, view))
    }

    pub(crate) fn lines_section(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        lines: &[Line],
    ) -> Result<(BlockId, ViewId), Error> {
        let (doc, order) = self.page(page)?;
        let (block, view, text) = new_block(doc, order, after, SECTION, None)?;
        section::write_lines(doc, &text, Gap::default(), lines, None)?;
        Ok((block, view))
    }

    pub(crate) fn write_paste_markdown(
        &mut self,
        page: &PageId,
        view: &ViewId,
        (at, delete): (usize, usize),
        text: &str,
        ours: bool,
    ) -> Result<Written, Error> {
        let mut items = markdown::paste(text, ours);
        items.retain(|item| !matches!(item, Item::Break));
        let (doc, order) = self.page(page)?;
        let shown = shown_section(order, view)?;
        let own = text_of(doc, &shown.block)?;
        let removed = SectionEdit::Splice {
            at,
            delete,
            insert: String::new(),
        };
        section::edit(doc, &own, &removed)?;
        let mut written = changed(page, &[&shown.block]);
        let mut caret = (shown.block.clone(), view.clone(), at - 1);
        let groups: Vec<Vec<Item>> = items
            .chunk_by(|a, b| matches!((a, b), (Item::Line(_), Item::Line(_))))
            .map(<[Item]>::to_vec)
            .collect();
        let written_lines = |group: Option<&Vec<Item>>| {
            group.is_some_and(|items| matches!(items[0], Item::Line(_)))
        };
        if let Some(last) = groups.len().checked_sub(1) {
            let (gap, home) = section::part(doc, &own, at)?;
            let rest = (gap.below(), doc.length(&own));
            let continues = rest.0 < rest.1;
            let leads = written_lines(groups.first());
            let own_last = gap.at == 0 && (continues || !leads);
            let hosted = if own_last { last } else { 0 };
            let hosts = written_lines(groups.get(hosted));
            let moved = if continues && !own_last && !(hosts && last == 0) {
                value_link::carry(doc, &own, rest.0)?;
                let spans: Vec<Span> = doc.spans(&own)?.collect();
                cut(doc, &own, rest.0)?;
                Some(spans)
            } else {
                None
            };
            if gap.empty && !hosts {
                if gap.at > 0 {
                    doc.splice_text(&own, gap.at, 1, "")?;
                } else if continues {
                    section::drop_first(doc, &own)?;
                }
            }
            let mut after = if own_last {
                order.above(view).map(|above| above.id.clone())
            } else {
                Some(view.clone())
            };
            let mut below = None;
            for (index, group) in groups.iter().enumerate() {
                below = None;
                let (block, made, end) = match &group[0] {
                    Item::Code { language, text, .. } => {
                        let made = self.text_block(page, after.as_ref(), Some(language), text)?;
                        (made.0, made.1, text.encode_utf16().count())
                    }
                    Item::Math(text) => {
                        let made = self.text_block(page, after.as_ref(), None, text)?;
                        (made.0, made.1, text.encode_utf16().count())
                    }
                    _ => {
                        let lines: Vec<Line> = group
                            .iter()
                            .filter_map(|item| match item {
                                Item::Line(line) => Some(line.clone()),
                                _ => None,
                            })
                            .collect();
                        let (made, gap) = if index == hosted {
                            ((shown.block.clone(), view.clone()), gap)
                        } else {
                            let (doc, order) = self.page(page)?;
                            let made = new_block(doc, order, after.as_ref(), SECTION, None)?;
                            if index == 0 || index == last {
                                set_tile(doc, order, &made.1, shown.tile)?;
                            }
                            ((made.0, made.1), Gap::default())
                        };
                        let doc = self.page_doc(page)?;
                        let text = text_of(doc, &made.0)?;
                        let end = section::write_lines(doc, &text, gap, &lines, home.as_deref())?;
                        below = Some(text);
                        (made.0, made.1, end - 1)
                    }
                };
                written
                    .changed
                    .push(Changed::Block(page.clone(), block.clone()));
                after = Some(made.clone());
                caret = (block, made, end);
            }
            let (doc, order) = self.page(page)?;
            if let Some(spans) = moved {
                let text = match below {
                    Some(text) => text,
                    None => {
                        let (block, made, text) =
                            new_block(doc, order, after.as_ref(), SECTION, None)?;
                        set_tile(doc, order, &made, shown.tile)?;
                        written.changed.push(Changed::Block(page.clone(), block));
                        text
                    }
                };
                section::write_spans(doc, spans, rest, &text, None)?;
            } else if own_last && !hosts && !continues {
                remove(doc, order, &shown)?;
            }
        }
        written.created = Some(Created::Caret {
            block: caret.0,
            view: caret.1,
            at: caret.2,
        });
        Ok(written)
    }

    pub(crate) fn write_add_section(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        text: &str,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let (block, view, content) = new_block(doc, order, after, SECTION, id)?;
        section::fill(doc, &content, text)?;
        let mut written = Written::views(page);
        written.created = Some(Created::Block { block, view });
        Ok(written)
    }

    pub(crate) fn write_edit_section(
        &mut self,
        page: &PageId,
        block: &BlockId,
        edits: &[SectionEdit],
    ) -> Result<Written, Error> {
        let template = self.template_of(page)?;
        let mut shown = Vec::with_capacity(edits.len());
        for edit in edits {
            shown.push(match edit {
                SectionEdit::Value { formula, .. } => {
                    calculation::check_formula(formula)?;
                    self.formula_stays_in_template(formula, template.as_ref())?;
                    Some(self.first_shown(formula))
                }
                _ => None,
            });
        }
        let doc = self.page_doc(page)?;
        let text = text_of(doc, block)?;
        let added = edits
            .iter()
            .filter(|edit| matches!(edit, SectionEdit::Value { .. }))
            .count();
        if section::value_runs(doc, &text)?.len() + added > section_value::MAX_VALUES {
            return Err(Error::TooLarge);
        }
        for (edit, shown) in edits.iter().zip(shown) {
            match (edit, shown) {
                (SectionEdit::Value { at, formula }, Some(shown)) => section::edit(
                    doc,
                    &text,
                    &SectionEdit::Insert {
                        at: *at,
                        text: section::VALUE.into(),
                        marks: vec![TextMark::Value {
                            formula: formula.clone(),
                            shown,
                            id: None,
                        }],
                    },
                )?,
                (edit, _) => section::edit(doc, &text, edit)?,
            }
        }
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_break_section(
        &mut self,
        page: &PageId,
        view: &ViewId,
        at: usize,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let shown = shown_section(order, view)?;
        let text = text_of(doc, &shown.block)?;
        if !section::is_marker(doc, &text, at) {
            return Err(Error::OutOfRange);
        }
        let end = section::paragraph_end(doc, &text, at);
        let length = doc.length(&text);
        if at == 0 {
            section::drop_first(doc, &text)?;
            return Ok(changed(page, &[&shown.block]));
        }
        let (block, made, content) = new_block(doc, order, Some(view), SECTION, id)?;
        if end < length {
            section::copy(doc, &text, (end, length), &content)?;
        } else {
            section::start(doc, &content, 0, TextStyle::Paragraph)?;
        }
        cut(doc, &text, at)?;
        set_tile(doc, order, &made, shown.tile)?;
        let mut written = changed(page, &[&shown.block]);
        written.created = Some(Created::Block { block, view: made });
        Ok(written)
    }

    pub(crate) fn write_join_section(
        &mut self,
        page: &PageId,
        view: &ViewId,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let lower = shown_section(order, view)?;
        let upper = order.above(view).cloned().ok_or(Error::SectionBoundary)?;
        if upper.kind != BlockKind::Section {
            return Err(Error::SectionBoundary);
        }
        join(doc, order, &upper, &lower)?;
        Ok(changed(page, &[&upper.block, &lower.block]))
    }

    pub(crate) fn write_turn_paragraph_into(
        &mut self,
        page: &PageId,
        view: &ViewId,
        at: usize,
        kind: (BlockKind, &str),
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let shown = shown_section(order, view)?;
        let text = text_of(doc, &shown.block)?;
        if !section::is_marker(doc, &text, at) {
            return Err(Error::OutOfRange);
        }
        let end = section::paragraph_end(doc, &text, at);
        let length = doc.length(&text);
        let index = (0..at)
            .filter(|unit| section::is_marker(doc, &text, *unit))
            .count();
        let mut line = section::paragraphs(doc, &text)?
            .into_iter()
            .nth(index)
            .ok_or(Error::NotFound)?;
        self.show_mentions(std::slice::from_mut(&mut line), &[], section_value::HIDDEN)?;
        let (doc, order) = self.page(page)?;
        let (block, made, content) = new_block(doc, order, Some(view), kind, id)?;
        doc.splice_text(&content, 0, 0, &line.text())?;
        let mut trailing = None;
        if end < length {
            let (below_block, rest, below) = new_block(doc, order, Some(&made), SECTION, None)?;
            section::copy(doc, &text, (end, length), &below)?;
            set_tile(doc, order, &rest, shown.tile)?;
            trailing = Some(below_block);
        }
        cut(doc, &text, at)?;
        if at == 0 {
            remove(doc, order, &shown)?;
        }
        let mut written = changed(page, &[&shown.block]);
        if let Some(trailing) = trailing {
            written.changed.push(Changed::Block(page.clone(), trailing));
        }
        written.created = Some(Created::Block { block, view: made });
        Ok(written)
    }

    pub(crate) fn write_turn_into_section(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let entry = model::of_kind(doc, block.as_str(), BlockKind::Code)
            .or_else(|| model::of_kind(doc, block.as_str(), BlockKind::Math))
            .ok_or(Error::NotFound)?;
        let text = model::child(doc, &entry, TEXT).ok_or(Error::NotFound)?;
        into_section(doc, &entry, &text)?;
        order.set_kind(block, BlockKind::Section);
        let mut target = order
            .placed_views()
            .find(|view| &view.block == block)
            .cloned()
            .ok_or(Error::NotFound)?;
        let mut blocks = vec![block.clone()];
        if let Some(above) = order.above(&target.id).map(|above| above.id.clone())
            && let Some((upper, lower)) = joinable(order, &above)
        {
            join(doc, order, &upper, &lower)?;
            blocks.push(upper.block.clone());
            target = upper;
        }
        if let Some((upper, lower)) = joinable(order, &target.id) {
            join(doc, order, &upper, &lower)?;
            blocks.push(lower.block.clone());
        }
        let mut written = changed(page, &blocks.iter().collect::<Vec<_>>());
        written.created = Some(Created::Block {
            block: target.block,
            view: target.id,
        });
        Ok(written)
    }
}

pub(crate) fn into_section(doc: &mut AutoCommit, entry: &ObjId, text: &ObjId) -> Result<(), Error> {
    if doc.object_type(text)? != ObjType::Text {
        return Err(Error::WrongKind);
    }
    let breaks: Vec<usize> = doc
        .text(text)?
        .encode_utf16()
        .enumerate()
        .filter(|(_, unit)| *unit == u16::from(b'\n'))
        .map(|(at, _)| at)
        .collect();
    for at in breaks.into_iter().rev() {
        doc.splice_text(text, at, 1, "")?;
        section::start(doc, text, at, TextStyle::Paragraph)?;
    }
    section::start(doc, text, 0, TextStyle::Paragraph)?;
    doc.put(entry, KIND, "section")?;
    Ok(())
}
