use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::marks::{ExpandMark, Mark};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, Span, Value, hydrate, iter::Spans,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::callout::{self, CALLOUT, Callout};
use crate::marks;
use crate::model::{self, STYLE, TEXT};
use crate::page_edit::width;
use crate::template::Names;
use crate::{Error, ParagraphId, TextStyle, section_value, value_link};

pub(crate) const ID: &str = "id";
pub(crate) const INDENT: &str = "indent";
pub(crate) const MAX_INDENT: u8 = 6;
const MARKS: [&str; 5] = ["bold", "italic", "strike", "code", "link"];
pub(crate) const VALUE: &str = "\u{fffc}";
pub(crate) const VALUE_MARK: &str = "value";

#[derive(Serialize, Deserialize)]
struct Stored {
    f: String,
    v: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    i: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextMark {
    Bold,
    Italic,
    Strike,
    Code,
    Link(String),
    Mention {
        target: String,
        #[serde(skip)]
        shown: String,
    },
    Value {
        formula: String,
        shown: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    #[serde(skip)]
    Added,
    #[serde(skip)]
    Removed,
    #[serde(skip)]
    Was,
}

impl TextMark {
    fn atomic(&self) -> bool {
        matches!(self, Self::Mention { .. } | Self::Value { .. })
    }

    pub(crate) fn mention(target: String) -> Self {
        let shown = target
            .strip_prefix("date:")
            .or_else(|| crate::text_mention::agent(&target).map(|(_, name)| name))
            .unwrap_or("Page")
            .into();
        Self::Mention { target, shown }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::Strike => "strike",
            Self::Code => "code",
            Self::Link(_) => "link",
            Self::Mention { .. } => "mention",
            Self::Value { .. } => VALUE_MARK,
            Self::Added => "history-added",
            Self::Removed => "history-removed",
            Self::Was => "history-was",
        }
    }

    fn renamed(self, names: &Names) -> Self {
        match self {
            Self::Link(url) => Self::Link(names.within(&url)),
            Self::Mention { target, .. } => Self::mention(names.within(&target)),
            Self::Value { formula, shown, .. } => Self::Value {
                formula: names.within(&formula),
                shown,
                id: None,
            },
            mark => mark,
        }
    }

    pub(crate) fn value(&self) -> ScalarValue {
        match self {
            Self::Link(url) | Self::Mention { target: url, .. } => {
                ScalarValue::Str(url.as_str().into())
            }
            Self::Value { formula, shown, id } => {
                let stored = Stored {
                    f: formula.clone(),
                    v: shown.clone(),
                    i: id.clone(),
                };
                ScalarValue::Str(json!(stored).to_string().into())
            }
            _ => ScalarValue::Boolean(true),
        }
    }

    pub(crate) fn of(name: &str, value: &ScalarValue) -> Option<Self> {
        match (name, value) {
            ("bold", ScalarValue::Boolean(true)) => Some(Self::Bold),
            ("italic", ScalarValue::Boolean(true)) => Some(Self::Italic),
            ("strike", ScalarValue::Boolean(true)) => Some(Self::Strike),
            ("code", ScalarValue::Boolean(true)) => Some(Self::Code),
            ("mention", ScalarValue::Str(target)) if crate::text_mention::valid(target) => {
                Some(Self::mention(target.to_string()))
            }
            ("history-added", ScalarValue::Boolean(true)) => Some(Self::Added),
            ("history-removed", ScalarValue::Boolean(true)) => Some(Self::Removed),
            ("history-was", ScalarValue::Boolean(true)) => Some(Self::Was),
            ("link", ScalarValue::Str(url)) => Some(Self::Link(url.to_string())),
            (VALUE_MARK, ScalarValue::Str(stored)) => serde_json::from_str::<Stored>(stored)
                .ok()
                .map(|stored| Self::Value {
                    formula: stored.f,
                    shown: stored.v,
                    id: stored.i,
                }),
            _ => None,
        }
    }
}

pub(crate) fn expand(name: &str) -> ExpandMark {
    match name {
        "bold" | "italic" | "strike" => ExpandMark::After,
        _ => ExpandMark::None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionEdit {
    Splice {
        at: usize,
        delete: usize,
        insert: String,
    },
    Insert {
        at: usize,
        text: String,
        marks: Vec<TextMark>,
    },
    Split {
        at: usize,
        style: TextStyle,
    },
    Style {
        at: usize,
        style: TextStyle,
    },
    Mark {
        start: usize,
        end: usize,
        mark: TextMark,
    },
    Unmark {
        start: usize,
        end: usize,
        mark: TextMark,
    },
    Clear {
        start: usize,
        end: usize,
    },
    Value {
        at: usize,
        formula: String,
    },
    Indent {
        at: usize,
        level: u8,
    },
    Callout {
        at: usize,
        callout: Option<Callout>,
    },
    Append {
        style: TextStyle,
    },
}

impl SectionEdit {
    pub(crate) fn typing(&self) -> bool {
        match self {
            Self::Splice { .. } => true,
            Self::Insert { marks, .. } => !marks.iter().any(TextMark::atomic),
            _ => false,
        }
    }

    pub(crate) fn typed(&self) -> &str {
        match self {
            Self::Splice { insert: text, .. } | Self::Insert { text, .. } => text,
            _ => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub marks: Vec<TextMark>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub id: ParagraphId,
    pub style: TextStyle,
    pub indent: u8,
    pub callout: Option<Callout>,
    pub runs: Vec<Run>,
}

impl Paragraph {
    pub fn text(&self) -> String {
        self.runs
            .iter()
            .map(|run| shown_text(&run.text, &run.marks))
            .collect()
    }
}

pub(crate) fn shown_text(text: &str, marks: &[TextMark]) -> String {
    match marks.iter().find_map(|mark| match mark {
        TextMark::Value { shown, .. } | TextMark::Mention { shown, .. } => Some(shown),
        _ => None,
    }) {
        Some(shown) => text.replace(VALUE, section_value::or_dash(shown)),
        None => text.to_string(),
    }
}

pub(crate) fn show_values(paragraphs: &mut [Paragraph], instead: impl Fn(&str) -> Option<String>) {
    let runs = paragraphs.iter_mut().flat_map(|known| &mut known.runs);
    for mark in runs.flat_map(|run| &mut run.marks) {
        if let TextMark::Value { formula, shown, .. } = mark
            && let Some(other) = instead(formula)
        {
            *shown = other;
        }
    }
}

pub(crate) fn content(doc: &AutoCommit, entry: &ObjId) -> Result<ObjId, Error> {
    model::child(doc, entry, TEXT).ok_or(Error::NotFound)
}

pub(crate) fn create(doc: &mut AutoCommit, entry: &ObjId) -> Result<ObjId, Error> {
    Ok(doc.put_object(entry, TEXT, ObjType::Text)?)
}

pub(crate) fn start(
    doc: &mut AutoCommit,
    text: &ObjId,
    at: usize,
    style: TextStyle,
) -> Result<(), Error> {
    let marker = doc.split_block(text, at)?;
    doc.put(&marker, ID, ParagraphId::new()?.as_str())?;
    doc.put(&marker, STYLE, model::style_name(style)?)?;
    Ok(())
}

pub(crate) fn fill(doc: &mut AutoCommit, text: &ObjId, lines: &str) -> Result<(), Error> {
    for line in lines.split('\n') {
        let end = doc.length(text);
        start(doc, text, end, TextStyle::Paragraph)?;
        doc.splice_text(text, end + 1, 0, line)?;
    }
    Ok(())
}

pub(crate) fn marker(doc: &AutoCommit, text: &ObjId, at: usize) -> Option<ObjId> {
    match doc.get(text, at).ok().flatten() {
        Some((Value::Object(ObjType::Map), id)) => Some(id),
        _ => None,
    }
}

fn scalar(map: &hydrate::Map, key: &str) -> Option<String> {
    match map.get(key) {
        Some(hydrate::Value::Scalar(ScalarValue::Str(value))) => Some(value.to_string()),
        _ => None,
    }
}

fn level(map: &hydrate::Map) -> u8 {
    match map.get(INDENT) {
        Some(hydrate::Value::Scalar(ScalarValue::Uint(level))) => u8::try_from(*level).unwrap_or(0),
        _ => 0,
    }
}

fn indent_of(doc: &AutoCommit, marker: &ObjId) -> Result<u64, Error> {
    Ok(match doc.get(marker, INDENT)? {
        Some((Value::Scalar(value), _)) => match value.as_ref() {
            ScalarValue::Uint(level) => *level,
            _ => 0,
        },
        _ => 0,
    })
}

pub(crate) fn paragraphs(doc: &AutoCommit, text: &ObjId) -> Result<Vec<Paragraph>, Error> {
    Ok(paragraphs_in(doc.spans(text)?))
}

pub(crate) fn paragraphs_in(spans: Spans) -> Vec<Paragraph> {
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    for span in spans {
        match span {
            Span::Block(map) => paragraphs.push(Paragraph {
                id: scalar(&map, ID)
                    .and_then(|id| ParagraphId::parse(&id))
                    .unwrap_or_else(|| ParagraphId::stored("")),
                style: model::style(scalar(&map, STYLE).as_deref()),
                indent: level(&map),
                callout: Callout::below(paragraphs.last(), scalar(&map, CALLOUT).as_deref()),
                runs: Vec::new(),
            }),
            Span::Text { text, marks } => {
                let Some(paragraph) = paragraphs.last_mut() else {
                    continue;
                };
                let mut marks = found(marks.as_deref());
                marks.sort_by_key(TextMark::name);
                if text != VALUE && crate::text_mention::in_marks(&marks).is_some() {
                    paragraph.runs.extend(text.chars().map(|ch| {
                        let mut marks = marks.clone();
                        if !VALUE.starts_with(ch) {
                            marks.retain(|mark| !matches!(mark, TextMark::Mention { .. }));
                        }
                        Run {
                            text: ch.into(),
                            marks,
                        }
                    }));
                } else {
                    paragraph.runs.push(Run { text, marks });
                }
            }
        }
    }
    paragraphs
}

fn inside(doc: &AutoCommit, text: &ObjId, at: usize) -> bool {
    at >= 1 && at <= doc.length(text) && model::on_boundary(doc, text, at)
}

fn range(doc: &AutoCommit, text: &ObjId, start: usize, end: usize) -> Result<(), Error> {
    if start < end && inside(doc, text, start) && inside(doc, text, end) {
        Ok(())
    } else {
        Err(Error::OutOfRange)
    }
}

pub(crate) fn mark(
    doc: &mut AutoCommit,
    text: &ObjId,
    start: usize,
    end: usize,
    mark: &TextMark,
) -> Result<(), Error> {
    let name = mark.name();
    let span = Mark::new(name.to_owned(), mark.value(), start, end);
    doc.mark(text, span, expand(name))?;
    Ok(())
}

fn unmark(
    doc: &mut AutoCommit,
    text: &ObjId,
    start: usize,
    end: usize,
    name: &str,
) -> Result<(), Error> {
    doc.unmark(text, name, start, end, expand(name))?;
    Ok(())
}

fn laid(doc: &AutoCommit, text: &ObjId, (start, end): (usize, usize)) -> Result<Vec<Mark>, Error> {
    let mut laid = marks::of(doc, text, None)?;
    laid.retain(|mark| mark.start < end && start < mark.end);
    Ok(laid)
}

fn clear(
    doc: &mut AutoCommit,
    text: &ObjId,
    (start, end): (usize, usize),
    goes: impl Fn(&str) -> bool,
) -> Result<(), Error> {
    let laid = laid(doc, text, (start, end))?;
    let names: BTreeSet<&str> = laid.iter().map(Mark::name).collect();
    for name in names.into_iter().filter(|name| goes(name)) {
        unmark(doc, text, start, end, name)?;
    }
    Ok(())
}

fn marks_at(doc: &AutoCommit, text: &ObjId, at: usize) -> Result<Vec<TextMark>, Error> {
    Ok(found(Some(&doc.get_marks(text, at, None)?)))
}

fn marks_between(
    doc: &AutoCommit,
    text: &ObjId,
    (start, end): (usize, usize),
) -> Result<Vec<TextMark>, Error> {
    let mut marks = marks_at(doc, text, start - 1)?;
    let after = match doc.length(text) {
        length if end < length => marks_at(doc, text, end)?,
        _ => Vec::new(),
    };
    marks.retain(|mark| expand(mark.name()) == ExpandMark::After || after.contains(mark));
    Ok(marks)
}

pub(crate) fn edit(doc: &mut AutoCommit, text: &ObjId, edit: &SectionEdit) -> Result<(), Error> {
    match edit {
        SectionEdit::Splice { at, delete, insert } => {
            let end = at.checked_add(*delete).ok_or(Error::OutOfRange)?;
            if !inside(doc, text, *at) || !inside(doc, text, end) {
                return Err(Error::OutOfRange);
            }
            let delete = isize::try_from(*delete).map_err(|_| Error::OutOfRange)?;
            doc.splice_text(text, *at, delete, insert)?;
            let end = at + width(insert);
            if end > *at {
                let around = marks_between(doc, text, (*at, end))?;
                for mark in marks_at(doc, text, *at)? {
                    if MARKS.contains(&mark.name()) && !around.contains(&mark) {
                        unmark(doc, text, *at, end, mark.name())?;
                    }
                }
            }
        }
        SectionEdit::Insert {
            at,
            text: inserted,
            marks,
        } => {
            if !inside(doc, text, *at) {
                return Err(Error::OutOfRange);
            }
            doc.splice_text(text, *at, 0, inserted)?;
            let end = at + width(inserted);
            if end > *at {
                let got = marks_at(doc, text, *at)?;
                for name in MARKS {
                    let wanted = marks.iter().find(|mark| mark.name() == name);
                    let has = got.iter().find(|mark| mark.name() == name);
                    match (wanted, has) {
                        (Some(wanted), has) if has != Some(wanted) => {
                            mark(doc, text, *at, end, wanted)?;
                        }
                        (None, Some(_)) => unmark(doc, text, *at, end, name)?,
                        _ => {}
                    }
                }
                for found in marks.iter().filter(|found| found.atomic()) {
                    mark(doc, text, *at, end, found)?;
                }
            }
        }
        SectionEdit::Split { at, style } => {
            if !inside(doc, text, *at) {
                return Err(Error::OutOfRange);
            }
            let above = (0..*at).rev().find_map(|unit| marker(doc, text, unit));
            let from = above.ok_or(Error::OutOfRange)?;
            let (level, callout) = (indent_of(doc, &from)?, model::string(doc, &from, CALLOUT));
            let above = marker(doc, text, at - 1).is_some();
            let pos = if above { at - 1 } else { *at };
            start(doc, text, pos, *style)?;
            if let Some(made) = marker(doc, text, pos) {
                doc.put(&made, INDENT, level)?;
                callout::set(doc, &made, callout)?;
            }
        }
        SectionEdit::Indent { at, level } => {
            if *level > MAX_INDENT {
                return Err(Error::OutOfRange);
            }
            let found = marker(doc, text, *at).ok_or(Error::OutOfRange)?;
            if indent_of(doc, &found)? != u64::from(*level) {
                doc.put(&found, INDENT, u64::from(*level))?;
            }
        }
        SectionEdit::Callout { at, callout } => {
            let found = marker(doc, text, *at).ok_or(Error::OutOfRange)?;
            callout::set(doc, &found, callout.as_ref().map(Callout::stored))?;
        }
        SectionEdit::Append { style } => {
            let end = doc.length(text);
            start(doc, text, end, *style)?;
        }
        SectionEdit::Style { at, style } => {
            let found = marker(doc, text, *at).ok_or(Error::OutOfRange)?;
            let name = model::style_name(*style)?;
            if model::style(model::string(doc, &found, STYLE).as_deref()) != *style {
                doc.put(&found, STYLE, name)?;
            }
        }
        SectionEdit::Mark {
            start,
            end,
            mark: added,
        } => {
            range(doc, text, *start, *end)?;
            let laid = laid(doc, text, (*start, *end))?;
            let stands = laid.iter().any(|known| {
                let known_as = TextMark::of(known.name(), known.value());
                known.start <= *start && *end <= known.end && known_as.as_ref() == Some(added)
            });
            if !stands {
                mark(doc, text, *start, *end, added)?;
            }
        }
        SectionEdit::Unmark {
            start,
            end,
            mark: removed,
        } => {
            range(doc, text, *start, *end)?;
            clear(doc, text, (*start, *end), |name| name == removed.name())?;
        }
        SectionEdit::Clear { start, end } => {
            range(doc, text, *start, *end)?;
            clear(doc, text, (*start, *end), |name| MARKS.contains(&name))?;
        }
        SectionEdit::Value { .. } => return Err(Error::WrongKind),
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValueRun {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) formula: String,
    pub(crate) stored: String,
    pub(crate) id: Option<String>,
}

pub(crate) fn value_runs(doc: &AutoCommit, text: &ObjId) -> Result<Vec<ValueRun>, Error> {
    let mut runs: Vec<ValueRun> = marks::of_text(doc, text)?
        .iter()
        .filter_map(|found| match TextMark::of(found.name(), found.value()) {
            Some(TextMark::Value { formula, shown, id }) => Some(ValueRun {
                start: found.start,
                end: found.end,
                formula,
                stored: shown,
                id,
            }),
            _ => None,
        })
        .collect();
    runs.sort_by_key(|run| run.start);
    Ok(runs)
}

pub(crate) fn set_value(
    doc: &mut AutoCommit,
    text: &ObjId,
    run: &ValueRun,
    shown: &str,
) -> Result<(), Error> {
    unmark(doc, text, run.start, run.end, VALUE_MARK)?;
    let value = TextMark::Value {
        formula: run.formula.clone(),
        shown: shown.into(),
        id: run.id.clone(),
    };
    mark(doc, text, run.start, run.end, &value)
}

pub(crate) fn editor_text(doc: &AutoCommit, text: &ObjId) -> Result<String, Error> {
    let mut raw = doc.text(text)?;
    if let Some(line) = raw.strip_prefix(VALUE)
        && !line.contains(VALUE)
    {
        raw.drain(..VALUE.len());
        return Ok(raw);
    }
    raw.clear();
    let mut lines = doc
        .spans(text)?
        .skip_while(|span| !matches!(span, Span::Block(_)));
    lines.next();
    for span in lines {
        match span {
            Span::Block(_) => raw.push('\n'),
            Span::Text { text: part, .. } => raw.push_str(&part),
        }
    }
    Ok(raw)
}

pub(crate) fn plain(
    doc: &AutoCommit,
    text: &ObjId,
    mark: impl FnMut(&mut TextMark),
) -> Result<String, Error> {
    let mut lines = paragraphs(doc, text)?;
    lines
        .iter_mut()
        .flat_map(|line| &mut line.runs)
        .flat_map(|run| &mut run.marks)
        .for_each(mark);
    Ok(lines
        .iter()
        .map(Paragraph::text)
        .collect::<Vec<_>>()
        .join("\n"))
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Gap {
    pub at: usize,
    pub empty: bool,
}

impl Gap {
    pub(crate) fn below(self) -> usize {
        self.at + usize::from(self.empty)
    }
}

pub(crate) fn write_lines(
    doc: &mut AutoCommit,
    text: &ObjId,
    gap: Gap,
    lines: &[crate::markdown::Line],
    home: Option<&str>,
) -> Result<usize, Error> {
    let fresh = doc.length(text) == 0;
    let mut marked: Vec<(usize, usize, &TextMark)> = Vec::new();
    let mut at = gap.at;
    let mut callouts = HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        let (style, level) = (line.style, line.indent);
        if index == 0 && gap.empty {
            edit(doc, text, &SectionEdit::Style { at, style })?;
        } else {
            start(doc, text, at, style)?;
        }
        if level > 0 || index == 0 && gap.empty {
            edit(doc, text, &SectionEdit::Indent { at, level })?;
        }
        if let Some(made) = marker(doc, text, at) {
            let callout = match &line.callout {
                Some(c) => Some(c.resolve(&mut callouts, || None)?.stored()),
                None => home.map(str::to_owned),
            };
            callout::set(doc, &made, callout)?;
        }
        let content: String = line.runs.iter().map(|(run, _)| run.as_str()).collect();
        at += 1;
        doc.splice_text(text, at, 0, &content)?;
        for (run, marks) in &line.runs {
            let end = at + run.encode_utf16().count();
            for found in marks {
                match marked.last_mut() {
                    Some((_, until, last)) if *until == at && *last == found => *until = end,
                    _ => marked.push((at, end, found)),
                }
            }
            at = end;
        }
    }
    if !fresh {
        exact(doc, text, (gap.at, at), &[])?;
        let around: HashSet<&str> = marks::of(doc, text, None)?
            .iter()
            .filter(|mark| mark.start < at && gap.at < mark.end)
            .filter_map(|mark| TextMark::of(mark.name(), mark.value()))
            .map(|mark| mark.name())
            .collect();
        for name in around {
            unmark(doc, text, gap.at, at, name)?;
        }
    }
    for (start, end, found) in marked {
        mark(doc, text, start, end, found)?;
    }
    Ok(at)
}

pub(crate) fn begin(
    doc: &mut AutoCommit,
    text: &ObjId,
    at: usize,
    line: &Paragraph,
) -> Result<(), Error> {
    let marker = doc.split_block(text, at)?;
    doc.put(&marker, ID, line.id.as_str())?;
    doc.put(&marker, STYLE, model::style_name(line.style)?)?;
    doc.put(&marker, INDENT, u64::from(line.indent))?;
    callout::set(doc, &marker, line.callout.as_ref().map(Callout::stored))
}

pub(crate) fn part(
    doc: &mut AutoCommit,
    text: &ObjId,
    at: usize,
) -> Result<(Gap, Option<String>), Error> {
    if !inside(doc, text, at) {
        return Err(Error::OutOfRange);
    }
    let (start, found) = (0..at)
        .rev()
        .find_map(|unit| Some((unit, marker(doc, text, unit)?)))
        .ok_or(Error::OutOfRange)?;
    let end = paragraph_end(doc, text, start);
    let (typed, rest) = (start + 1 < at, at < end);
    if typed && rest {
        let style = match model::style(model::string(doc, &found, STYLE).as_deref()) {
            TextStyle::Todo { .. } => TextStyle::Todo { done: false },
            style @ (TextStyle::Bullet | TextStyle::Numbered) => style,
            _ => TextStyle::Paragraph,
        };
        edit(doc, text, &SectionEdit::Split { at, style })?;
    }
    let gap = Gap {
        at: match (typed, rest) {
            (true, true) => at,
            (true, false) => end,
            (false, _) => start,
        },
        empty: !typed && !rest,
    };
    Ok((gap, model::string(doc, &found, CALLOUT)))
}

pub(crate) fn drop_first(doc: &mut AutoCommit, text: &ObjId) -> Result<(), Error> {
    let end = paragraph_end(doc, text, 0);
    let length = doc.length(text);
    let units = |count: usize| isize::try_from(count).map_err(|_| Error::OutOfRange);
    if end < length {
        let first = marker(doc, text, 0).ok_or(Error::OutOfRange)?;
        let next = marker(doc, text, end).ok_or(Error::OutOfRange)?;
        for key in [ID, STYLE] {
            if let Some((Value::Scalar(value), _)) = doc.get(&next, key)? {
                doc.put(&first, key, value.into_owned())?;
            }
        }
        doc.put(&first, INDENT, indent_of(doc, &next)?)?;
        callout::set(doc, &first, model::string(doc, &next, CALLOUT))?;
        doc.splice_text(text, 1, units(end)?, "")?;
    } else {
        doc.splice_text(text, 1, units(end - 1)?, "")?;
        edit(
            doc,
            text,
            &SectionEdit::Style {
                at: 0,
                style: TextStyle::Paragraph,
            },
        )?;
        if let Some(first) = marker(doc, text, 0) {
            callout::set(doc, &first, None)?;
        }
    }
    Ok(())
}

pub(crate) fn paragraph_end(doc: &AutoCommit, text: &ObjId, at: usize) -> usize {
    let length = doc.length(text);
    (at + 1..length)
        .find(|&unit| marker(doc, text, unit).is_some())
        .unwrap_or(length)
}

pub(crate) fn is_marker(doc: &AutoCommit, text: &ObjId, at: usize) -> bool {
    marker(doc, text, at).is_some()
}

pub(crate) fn copy(
    doc: &mut AutoCommit,
    from: &ObjId,
    range: (usize, usize),
    to: &ObjId,
) -> Result<(), Error> {
    value_link::carry(doc, from, range.0)?;
    let spans: Vec<Span> = doc.spans(from)?.collect();
    write_spans(doc, spans, range, to, None)
}

pub(crate) fn copy_between(
    source: &AutoCommit,
    from: &ObjId,
    target: &mut AutoCommit,
    to: &ObjId,
    names: &Names,
) -> Result<(), Error> {
    let spans: Vec<Span> = source.spans(from)?.collect();
    write_spans(target, spans, (0, source.length(from)), to, Some(names))
}

pub(crate) fn letters(spans: &[Span]) -> String {
    let texts = spans.iter().map(|span| match span {
        Span::Text { text, .. } => text.as_str(),
        Span::Block(_) => "",
    });
    texts.collect()
}

pub(crate) fn lay(
    doc: &mut AutoCommit,
    text: &ObjId,
    spans: Vec<Span>,
    names: &Names,
) -> Result<(), Error> {
    let mut at = 0;
    let mut marked = Vec::new();
    for span in spans {
        match span {
            Span::Block(held) => {
                let kept = [ID, STYLE, CALLOUT].into_iter();
                let mut marker: HashMap<&str, hydrate::Value> = kept
                    .filter_map(|key| Some((key, ScalarValue::from(scalar(&held, key)?).into())))
                    .collect();
                let level = u64::from(level(&held));
                marker.insert(INDENT, ScalarValue::from(level).into());
                let marker = hydrate::Value::Map(marker.into());
                doc.batch_create_object(text, at, &marker, true)?;
                at += 1;
            }
            Span::Text { text, marks } => {
                let end = at + width(&text);
                marked.extend(
                    found(marks.as_deref())
                        .into_iter()
                        .map(|mark| (at, end, mark)),
                );
                at = end;
            }
        }
    }
    for (start, end, held) in marked {
        mark(doc, text, start, end, &held.renamed(names))?;
    }
    Ok(())
}

pub(crate) fn write_spans(
    doc: &mut AutoCommit,
    spans: Vec<Span>,
    (start, end): (usize, usize),
    to: &ObjId,
    names: Option<&Names>,
) -> Result<(), Error> {
    let mut index = 0;
    let mut inherits = doc.length(to) > 0;
    for span in spans {
        match span {
            Span::Block(map) => {
                if (start..end).contains(&index) {
                    let at = doc.length(to);
                    let made = doc.split_block(to, at)?;
                    for key in [ID, STYLE, CALLOUT] {
                        if let Some(value) = scalar(&map, key) {
                            doc.put(&made, key, value)?;
                        }
                    }
                    doc.put(&made, INDENT, u64::from(level(&map)))?;
                }
                index += 1;
            }
            Span::Text { text, marks } => {
                let units: Vec<u16> = text.encode_utf16().collect();
                let from_unit = start.saturating_sub(index).min(units.len());
                let to_unit = end.saturating_sub(index).min(units.len());
                index += units.len();
                if from_unit >= to_unit {
                    continue;
                }
                let piece = String::from_utf16_lossy(&units[from_unit..to_unit]);
                let at = doc.length(to);
                doc.splice_text(to, at, 0, &piece)?;
                let stop = at + (to_unit - from_unit);
                let marks: Vec<TextMark> = found(marks.as_deref())
                    .into_iter()
                    .map(|mark| match names {
                        Some(names) => mark.renamed(names),
                        None => mark,
                    })
                    .collect();
                if inherits || !marks.is_empty() {
                    exact(doc, to, (at, stop), &marks)?;
                }
                inherits |= !marks.is_empty();
            }
        }
    }
    Ok(())
}

pub(crate) fn found(marks: Option<&automerge::marks::MarkSet>) -> Vec<TextMark> {
    marks
        .iter()
        .flat_map(|set| set.iter())
        .filter_map(|(name, value)| TextMark::of(name, value))
        .collect()
}

pub(crate) fn exact(
    doc: &mut AutoCommit,
    text: &ObjId,
    (start, end): (usize, usize),
    marks: &[TextMark],
) -> Result<(), Error> {
    for name in MARKS {
        match marks.iter().find(|mark| mark.name() == name) {
            Some(kept) => mark(doc, text, start, end, kept)?,
            None if expand(name) == ExpandMark::After => unmark(doc, text, start, end, name)?,
            None => {}
        }
    }
    for kept in marks.iter().filter(|mark| !MARKS.contains(&mark.name())) {
        mark(doc, text, start, end, kept)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use automerge::ROOT;

    #[test]
    fn text_typed_into_a_first_paragraph_removed_meanwhile_stays_in_a_paragraph() {
        let mut doc = AutoCommit::new();
        let text = doc.put_object(ROOT, TEXT, ObjType::Text).unwrap();
        fill(&mut doc, &text, "/table\nIdeas").unwrap();
        let ideas = paragraphs(&doc, &text).unwrap()[1].clone();
        let mut other = doc.fork();
        drop_first(&mut doc, &text).unwrap();
        other.splice_text(&text, 3, 0, "x").unwrap();
        doc.merge(&mut other).unwrap();
        assert!(is_marker(&doc, &text, 0), "the first marker stays");
        let merged = paragraphs(&doc, &text).unwrap();
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text(), "xIdeas");
        assert_eq!((&merged[0].id, merged[0].style), (&ideas.id, ideas.style));
    }

    #[test]
    fn a_position_outside_the_text_is_refused() {
        let mut doc = AutoCommit::new();
        let text = doc.put_object(ROOT, TEXT, ObjType::Text).unwrap();
        fill(&mut doc, &text, "Plan").unwrap();
        for at in [0, 6, usize::MAX] {
            let refused = part(&mut doc, &text, at).err();
            assert_eq!(refused, Some(Error::OutOfRange), "{at}");
        }
    }
}
