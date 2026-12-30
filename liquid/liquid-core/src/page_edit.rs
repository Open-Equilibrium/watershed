use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::markdown::{self, Item, Line};
use crate::order::Order;
use crate::page_lines::Laid;
use crate::page_sheet::{MANY, Sheet, place_of, places_of};
use crate::passage_change::told;
use crate::revision_changes::ObjectChange;
use crate::section::{self, SectionEdit};
use crate::store::Store;
use crate::value_link::{Values, linked};
use crate::workspace::Written;
use crate::{
    ActionId, BlockId, BlockKind, Changed, Document, Error, Mutation, PageId, Paragraph, TextMark,
    View, Workspace, model,
};

pub const MAX_PASSAGES: usize = 100;
const NAMED: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Passage {
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassageError {
    Missing(String),
    Several(String, usize),
    Newer(String),
    Unread,
}

impl PassageError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Missing(_) => "not_found",
            Self::Several(..) => "ambiguous",
            Self::Newer(_) | Self::Unread => "conflict",
        }
    }
}

impl fmt::Display for PassageError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Missing(old) => write!(f, "The Page's text does not hold “{old}”."),
            Self::Several(old, count) if *count > MANY => write!(
                f,
                "The Page holds “{old}” more than {MANY} times. Give more of the text around it."
            ),
            Self::Several(old, count) => write!(
                f,
                "The Page holds “{old}” {count} times. Give more of the text around it."
            ),
            Self::Newer(old) => write!(
                f,
                "The text around “{old}” changed after this version. Read the Page again."
            ),
            Self::Unread => {
                f.write_str("Liquid no longer knows this version of the Page. Read it again.")
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Newer {
    pub(crate) paragraphs: HashSet<String>,
    blocks: HashSet<BlockId>,
    elsewhere: bool,
}

impl Newer {
    pub(crate) fn is_empty(&self) -> bool {
        self.paragraphs.is_empty() && self.blocks.is_empty() && !self.elsewhere
    }
}

fn typed_in(paragraphs: Option<Vec<Paragraph>>) -> Vec<Paragraph> {
    let mut paragraphs = paragraphs.unwrap_or_default();
    let runs = paragraphs.iter_mut().flat_map(|known| &mut known.runs);
    for mark in runs.flat_map(|run| &mut run.marks) {
        if let TextMark::Value { shown, id, .. } = mark {
            shown.clear();
            *id = None;
        }
    }
    paragraphs
}

pub(crate) fn named(old: &str) -> String {
    let mut short: String = old.trim().chars().take(NAMED).collect();
    if short.len() < old.trim().len() {
        short.push('…');
    }
    short
}

pub(crate) fn refused<T>(why: &str) -> Result<T, Error> {
    Err(Error::Refused(why.into()))
}

pub(crate) fn inexact<T>() -> Result<T, Error> {
    refused("This text cannot be written as Markdown exactly, so only a person can change it.")
}

pub(crate) fn width(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(crate) fn line_of(paragraph: Paragraph) -> Line {
    let runs = paragraph.runs.into_iter();
    Line {
        style: paragraph.style,
        indent: paragraph.indent,
        callout: paragraph.callout,
        runs: runs.map(|run| (run.text, run.marks)).collect(),
    }
}

pub(crate) fn inserted(mut at: usize, runs: &[(String, Vec<TextMark>)]) -> Vec<SectionEdit> {
    let mut edits = Vec::new();
    for (text, marks) in runs {
        let next = at + width(text);
        edits.push(SectionEdit::Insert {
            at,
            text: text.clone(),
            marks: marks.clone(),
        });
        at = next;
    }
    edits
}

fn line_at(at: usize, line: &Line, inside: bool) -> Vec<SectionEdit> {
    let mut edits = vec![SectionEdit::Indent {
        at,
        level: line.indent,
    }];
    if inside || line.callout.is_some() {
        edits.push(SectionEdit::Callout {
            at,
            callout: line.callout.clone(),
        });
    }
    edits.extend(inserted(at + 1, &line.runs));
    edits
}

fn added_all(at: usize, items: &[Item], mut inside: bool) -> Vec<SectionEdit> {
    let mut edits = Vec::new();
    for item in items.iter().rev() {
        let Item::Line(line) = item else { continue };
        edits.push(SectionEdit::Split {
            at: at.max(1),
            style: line.style,
        });
        edits.extend(line_at(at, line, inside));
        if at == 0 {
            inside = line.callout.is_some();
        }
    }
    edits
}

fn spliced(old: &str, new: &str) -> Option<(usize, usize, String)> {
    let before: Vec<char> = old.chars().collect();
    let after: Vec<char> = new.chars().collect();
    let same = |(a, b): &(&char, &char)| a == b;
    let head = before.iter().zip(&after).take_while(same).count();
    let tail = before[head..]
        .iter()
        .rev()
        .zip(after[head..].iter().rev())
        .take_while(same)
        .count();
    let text = |chars: &[char]| chars.iter().collect::<String>();
    let gone = text(&before[head..before.len() - tail]);
    let put = text(&after[head..after.len() - tail]);
    (gone != put).then(|| (width(&text(&before[..head])), width(&gone), put))
}

pub(crate) fn each_stands_once(mut read: String, passages: &[Passage]) -> Result<(), Error> {
    for passage in passages.iter().filter(|passage| !passage.old.is_empty()) {
        let old = passage.old.replace("\r\n", "\n");
        match places_of(&read, &old) {
            (0, _) => {}
            (1, at) => {
                read.replace_range(at..at + old.len(), &passage.new.replace("\r\n", "\n"));
            }
            (count, _) => return Err(Error::Passage(PassageError::Several(named(&old), count))),
        }
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn newer_than(&mut self, page: &PageId, read: &ActionId) -> Result<Newer, Error> {
        let unread = |_| Error::Passage(PassageError::Unread);
        let document = Document::Page(page.clone());
        let found = self.actions(std::slice::from_ref(read)).map_err(unread)?;
        let documents = std::slice::from_ref(&document);
        let heads = self.heads_at(documents, &found[0]).map_err(unread)?;
        let mut newer = Newer::default();
        let views = self.views(page, 0, usize::MAX)?;
        let doc = self.page_doc(page)?;
        let now: HashSet<_> = doc.get_heads().into_iter().collect();
        let same = |(_, heads): &(_, Vec<_>)| heads.iter().copied().collect::<HashSet<_>>() == now;
        if heads.first().is_some_and(same) {
            return Ok(newer);
        }
        let past = match heads.first() {
            Some((_, heads)) if model::has_all(doc, heads) => Some(model::earlier(doc, heads)?),
            _ => None,
        };
        let before = past
            .as_ref()
            .map(|past| Order::read(past).window(0, usize::MAX));
        newer.elsewhere |= before.is_none_or(|before| before != views);
        for view in views {
            let block = view.block.as_str();
            let past = past.as_deref();
            match view.kind {
                BlockKind::Section => {
                    let was = typed_in(past.and_then(|past| model::section(past, block)));
                    let ids = |list: &[Paragraph]| -> Vec<_> {
                        list.iter().map(|known| known.id.clone()).collect()
                    };
                    let now = typed_in(model::section(doc, block));
                    newer.elsewhere |= ids(&was) != ids(&now);
                    let was: HashMap<_, _> =
                        was.iter().map(|known| (known.id.as_str(), known)).collect();
                    let now = now.into_iter();
                    let changed =
                        now.filter(|paragraph| was.get(paragraph.id.as_str()) != Some(&paragraph));
                    newer
                        .paragraphs
                        .extend(changed.map(|paragraph| paragraph.id.to_string()));
                }
                BlockKind::Code | BlockKind::Math => {
                    let text = |doc| {
                        let code = model::code(doc, block).map(|code| (code.language, code.text));
                        (code, model::math(doc, block))
                    };
                    if past.map(text) != Some(text(doc)) {
                        newer.blocks.insert(view.block);
                    }
                }
                _ => {}
            }
        }
        Ok(newer)
    }

    fn sheet(
        &mut self,
        page: &PageId,
        view: View,
        hidden: &[String],
        (values, ids): (&mut Values, &mut impl Iterator<Item = String>),
    ) -> Result<Sheet, Error> {
        let (mut paragraphs, mut lines) = (Vec::new(), Vec::new());
        let item = match view.kind {
            BlockKind::Section => {
                paragraphs = self.section(page, &view.block)?.unwrap_or_default();
                let mut ids = values.add(&paragraphs, ids).into_iter();
                let shown = self.legible_section(page, &view.block, hidden)?.into_iter();
                lines.extend(shown.map(|known| linked(line_of(known), &mut ids)));
                for line in &lines {
                    values.remember(line);
                }
                Some(markdown::copy(&lines))
            }
            BlockKind::Code => self.code(page, &view.block)?.map(|code| {
                written_alone(Item::Code {
                    language: code.language,
                    text: code.text,
                    closed: true,
                })
            }),
            BlockKind::Math => {
                let math = self.math(page, &view.block)?;
                math.map(|math| written_alone(Item::Math(math)))
            }
            _ => None,
        };
        let read = item.map(|text| text + "\n");
        Ok(Sheet {
            view: Some(view),
            paragraphs,
            lines,
            text: read.clone().unwrap_or_default(),
            read,
            changes: Vec::new(),
            passages: Vec::new(),
            given: Vec::new(),
        })
    }

    pub(crate) fn sheets(
        &mut self,
        page: &PageId,
        hidden: &[String],
    ) -> Result<(Vec<Sheet>, Values), Error> {
        let mut ids = self.value_ids(page)?.into_iter();
        let mut values = Values::default();
        let mut sheets = Vec::new();
        for view in self.views(page, 0, usize::MAX)? {
            sheets.push(self.sheet(page, view, hidden, (&mut values, &mut ids))?);
        }
        Ok((sheets, values))
    }

    pub(crate) fn page_version(&mut self, page: &PageId) -> Result<Option<ActionId>, Error> {
        let read = [Document::Page(page.clone())];
        let mut newest = self.store.history_of(&read, None, 1)?;
        if newest.is_empty() {
            newest = self.store.history(None, 1)?;
        }
        Ok(newest.pop().map(|action| action.id))
    }

    pub(crate) fn write_edit_page(
        &mut self,
        page: &PageId,
        read: &ActionId,
        passages: &[Passage],
        hidden: &[String],
    ) -> Result<Written, Error> {
        if passages.len() > MAX_PASSAGES {
            return Err(Error::TooMany);
        }
        let newer = self.newer_than(page, read)?;
        let (sheets, values) = self.sheets_with(page, passages, hidden)?;
        self.write_sheets(page, &sheets, &values, &newer)
    }

    pub(crate) fn passages_fit(
        &mut self,
        page: &PageId,
        read: &ActionId,
        passages: &[Passage],
        hidden: &[String],
    ) -> Result<(), Error> {
        let fits = self.write_edit_page(page, read, passages, hidden);
        self.rollback();
        fits.map(drop)
    }

    pub(crate) fn values_removed(
        &mut self,
        page: &PageId,
        passages: &[Passage],
        hidden: &[String],
    ) -> Result<usize, Error> {
        if self.value_ids(page)?.is_empty() {
            return Ok(0);
        }
        let (sheets, values) = self.sheets_with(page, passages, hidden)?;
        Ok(values.removed(&sheets))
    }

    pub(crate) fn passages_told(
        &mut self,
        page: &PageId,
        passages: &[Passage],
        hidden: &[String],
    ) -> Result<Vec<ObjectChange>, Error> {
        let (sheets, values) = self.sheets_with(page, passages, hidden)?;
        Ok(sheets
            .iter()
            .flat_map(|sheet| told(sheet, &values))
            .collect())
    }

    fn sheets_with(
        &mut self,
        page: &PageId,
        passages: &[Passage],
        hidden: &[String],
    ) -> Result<(Vec<Sheet>, Values), Error> {
        let (mut sheets, mut values) = self.sheets(page, hidden)?;
        let mut above = markdown::write(Some(&self.title_as_read(page)?), &[], &|url| url.into());
        above.push_str(if self.row_of(page)?.is_some() {
            "\n\0\n\n"
        } else {
            "\n"
        });
        for passage in passages {
            let old = passage.old.replace("\r\n", "\n");
            let new = passage.new.replace("\r\n", "\n");
            if old.is_empty() {
                if !sheets.last().is_some_and(Sheet::holds_lines) {
                    sheets.push(Sheet::added());
                }
                if let Some(last) = sheets.last_mut() {
                    last.append(&new);
                }
                continue;
            }
            let (index, at) = place_of(&above, &sheets, &old)?;
            sheets[index].replace(at, &new);
        }
        let added = passages
            .iter()
            .flat_map(|passage| crate::text_mention::targets(&passage.new));
        let present = sheets
            .iter()
            .filter(|s| !s.given.is_empty())
            .flat_map(|s| &s.lines)
            .flat_map(|l| &l.runs)
            .filter_map(|(_, marks)| marks.iter().find_map(crate::text_mention::target));
        for target in added.chain(present) {
            if let Some(title) = self.mention_title(&target, hidden)? {
                values.titles.insert(target, title);
            }
        }
        Ok((sheets, values))
    }

    fn write_sheets(
        &mut self,
        page: &PageId,
        sheets: &[Sheet],
        values: &Values,
        newer: &Newer,
    ) -> Result<Written, Error> {
        let changed = sheets.iter().filter(|sheet| !sheet.passages.is_empty());
        let (lines, sources): (Vec<&Sheet>, Vec<&Sheet>) =
            changed.partition(|sheet| sheet.holds_lines());
        for sheet in &sources {
            let view = sheet.view.as_ref();
            if view.is_some_and(|view| newer.blocks.contains(&view.block)) {
                let passage = sheet.passages[0].clone();
                return Err(Error::Passage(PassageError::Newer(passage)));
            }
        }
        let laid = lines.into_iter().map(|sheet| Laid::new(sheet, values));
        let laid = laid.collect::<Result<Vec<_>, _>>()?;
        if let Some(error) = laid.iter().find_map(|laid| laid.newer(newer)) {
            return Err(Error::Passage(error));
        }
        values.check(sheets)?;
        let mut written = Written::views(page);
        for laid in &laid {
            match &laid.sheet.view {
                Some(view) => self.edit_lines((page, view), laid, newer, &mut written)?,
                None => {
                    let items = (0..laid.items()).map(|new| laid.item(new)).collect();
                    let last = self.views(page, 0, usize::MAX)?.pop();
                    self.fill_after(page, last.map(|view| view.id), items, &mut written)?;
                }
            }
        }
        for sheet in sources {
            if let Some(view) = &sheet.view {
                self.edit_source((page, view), sheet, &mut written)?;
            }
        }
        Ok(written)
    }

    fn edit_section(
        &mut self,
        page: &PageId,
        view: &View,
        edits: Vec<SectionEdit>,
        written: &mut Written,
    ) -> Result<(), Error> {
        if edits.is_empty() {
            return Ok(());
        }
        let edit = Mutation::EditSection {
            page: page.clone(),
            block: view.block.clone(),
            edits,
        };
        self.step(&edit, written).map(drop)
    }

    fn edit_source(
        &mut self,
        (page, view): (&PageId, &View),
        sheet: &Sheet,
        written: &mut Written,
    ) -> Result<(), Error> {
        let code = self.code(page, &view.block)?;
        let (now, language) = match code {
            Some(code) => (code.text, Some(code.language)),
            None => (self.math(page, &view.block)?.ok_or(Error::NotFound)?, None),
        };
        let only_inside = "A passage in a code or math Block changes only what is inside.";
        let mut items = markdown::parse(&sheet.text);
        let mut changes = false;
        let text = match (items.pop(), items.is_empty(), language) {
            (
                Some(Item::Code {
                    language: to, text, ..
                }),
                true,
                Some(from),
            ) => {
                if to != from {
                    changes = true;
                    let language = Mutation::SetCodeLanguage {
                        page: page.clone(),
                        block: view.block.clone(),
                        language: to,
                    };
                    self.step(&language, written)?;
                }
                text
            }
            (Some(Item::Math(text)), true, None) => text,
            _ => return refused(only_inside),
        };
        let edit = spliced(&now, &text);
        if edit.is_none() && !changes && sheet.read.as_ref() != Some(&sheet.text) {
            return refused(only_inside);
        }
        if let Some((at, delete, insert)) = edit {
            let edit = Mutation::EditText {
                page: page.clone(),
                block: view.block.clone(),
                at,
                delete,
                insert,
            };
            self.step(&edit, written)?;
        }
        Ok(())
    }

    fn edit_lines(
        &mut self,
        (page, view): (&PageId, &View),
        laid: &Laid,
        newer: &Newer,
        written: &mut Written,
    ) -> Result<(), Error> {
        let sources = &laid.sources;
        let mut marked: Vec<_> = laid
            .sheet
            .paragraphs
            .iter()
            .map(|p| p.callout.is_some())
            .collect();
        let mut edits = laid.blank_callouts(&mut marked);
        let (mut open, mut end) = (laid.filled.len(), laid.items());
        loop {
            let start = sources[..end].iter().rposition(Option::is_some);
            let above = start.and_then(|new| Some((new, sources[new]?)));
            let first = above.map_or(0, |(_, old)| old + 1);
            let added = start.map_or(0, |new| new + 1)..end;
            let added: Vec<Item> = added.map(|new| laid.item(new)).collect();
            let blank = laid.blank_end(newer).filter(|_| open == laid.filled.len());
            let prior = open.checked_sub(1).map_or(0, |i| laid.filled[i]);
            let place = Gap {
                inside: marked.get(prior).copied().unwrap_or(false),
                at: laid.end_of(open),
                first: above.is_none(),
                last: open == laid.filled.len(),
                blank: blank.map(|at| (at, marked[marked.len() - 1])),
            };
            self.add_items(page, view, &place, &added, &mut edits, written)?;
            for at in laid.filled[first..open].iter().copied().rev() {
                if at == 0 {
                    self.edit_section(page, view, std::mem::take(&mut edits), written)?;
                    let doc = self.page_doc(page)?;
                    let text = model::section_object(doc, view.block.as_str());
                    section::drop_first(doc, &text.ok_or(Error::NotFound)?)?;
                    let block = view.block.clone();
                    written.changed.push(Changed::Block(page.clone(), block));
                } else {
                    let end = laid.starts.get(at + 1).copied().unwrap_or(laid.total);
                    edits.push(SectionEdit::Splice {
                        at: laid.starts[at],
                        delete: end - laid.starts[at],
                        insert: String::new(),
                    });
                }
            }
            let Some((new, old)) = above else {
                break;
            };
            edits.extend(laid.rewritten(old, new)?);
            marked[laid.filled[old]] = laid.callouts[new].is_some();
            (open, end) = (old, new);
        }
        self.edit_section(page, view, edits, written)
    }

    fn add_items(
        &mut self,
        page: &PageId,
        view: &View,
        gap: &Gap,
        items: &[Item],
        edits: &mut Vec<SectionEdit>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let is_line = |item: &&Item| matches!(item, Item::Line(_));
        let lead = match gap.at {
            0 if gap.blank.is_none() && !items.iter().all(|item| is_line(&item)) => 0,
            _ => items.iter().take_while(is_line).count(),
        };
        let (lead, rest) = items.split_at(lead);
        if rest.is_empty() {
            edits.extend(gap.filled(lead));
            return Ok(());
        }
        let alone = gap.first && lead.is_empty();
        let tail = match gap.last && !alone {
            true => 0,
            false => rest.iter().rev().take_while(is_line).count(),
        };
        let (blocks, tail) = rest.split_at(rest.len() - tail);
        edits.extend(added_all(gap.at, tail, gap.inside));
        self.edit_section(page, view, std::mem::take(edits), written)?;
        if gap.last && !alone {
            self.fill_after(page, Some(view.id.clone()), blocks.to_vec(), written)?;
        } else {
            let at = if alone { 0 } else { gap.at };
            self.fill_before(page, (&view.id, at), blocks.to_vec(), written)?;
        }
        edits.extend(gap.filled(lead));
        Ok(())
    }
}

struct Gap {
    inside: bool,
    at: usize,
    first: bool,
    last: bool,
    blank: Option<(usize, bool)>,
}

impl Gap {
    fn filled(&self, items: &[Item]) -> Vec<SectionEdit> {
        let (Some((at, inside)), Some((Item::Line(line), rest))) =
            (self.blank, items.split_first())
        else {
            return added_all(self.at, items, self.inside);
        };
        let style = line.style;
        let below = at + 1 + width(&line.text());
        let mut edits = vec![SectionEdit::Style { at, style }];
        edits.extend(line_at(at, line, inside));
        edits.extend(added_all(below, rest, line.callout.is_some()));
        edits
    }
}

fn written_alone(item: Item) -> String {
    markdown::write(None, &[item], &|url| url.to_string())
}
