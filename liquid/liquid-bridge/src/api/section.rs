use liquid_core::{Paragraph, SectionEdit, TextMark};

use super::workspace::{BridgeTextStyle, units};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMarkKind {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMark {
    pub kind: BridgeMarkKind,
    pub url: Option<String>,
    pub formula: Option<String>,
    pub shown: Option<String>,
}

impl BridgeMark {
    pub(crate) fn to_core(&self) -> Result<TextMark, String> {
        Ok(match self.kind {
            BridgeMarkKind::Bold => TextMark::Bold,
            BridgeMarkKind::Italic => TextMark::Italic,
            BridgeMarkKind::Strike => TextMark::Strike,
            BridgeMarkKind::Code => TextMark::Code,
            BridgeMarkKind::Link => TextMark::Link(self.url.clone().ok_or("url is missing")?),
            BridgeMarkKind::Value => TextMark::Value {
                formula: self.formula.clone().ok_or("formula is missing")?,
                shown: self.shown.clone().ok_or("shown is missing")?,
            },
        })
    }

    pub(crate) fn of(mark: &TextMark) -> Self {
        let (kind, url, formula, shown) = match mark {
            TextMark::Bold => (BridgeMarkKind::Bold, None, None, None),
            TextMark::Italic => (BridgeMarkKind::Italic, None, None, None),
            TextMark::Strike => (BridgeMarkKind::Strike, None, None, None),
            TextMark::Code => (BridgeMarkKind::Code, None, None, None),
            TextMark::Link(url) => (BridgeMarkKind::Link, Some(url.clone()), None, None),
            TextMark::Value { formula, shown } => (
                BridgeMarkKind::Value,
                None,
                Some(formula.clone()),
                Some(shown.clone()),
            ),
        };
        Self {
            kind,
            url,
            formula,
            shown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSectionEditKind {
    Splice,
    Insert,
    Split,
    Style,
    Mark,
    Unmark,
    Clear,
    Value,
    Indent,
    Append,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSectionEdit {
    pub kind: BridgeSectionEditKind,
    pub at: i64,
    pub end: i64,
    pub text: String,
    pub style: BridgeTextStyle,
    pub marks: Vec<BridgeMark>,
    pub level: u8,
}

impl BridgeSectionEdit {
    pub(crate) fn to_core(&self) -> Result<SectionEdit, String> {
        let at = units(self.at, "at")?;
        let end = || units(self.end, "end");
        let mark = || self.marks.first().ok_or("marks is empty")?.to_core();
        Ok(match self.kind {
            BridgeSectionEditKind::Splice => SectionEdit::Splice {
                at,
                delete: end()?.checked_sub(at).ok_or("end is before at")?,
                insert: self.text.clone(),
            },
            BridgeSectionEditKind::Insert => SectionEdit::Insert {
                at,
                text: self.text.clone(),
                marks: self
                    .marks
                    .iter()
                    .map(BridgeMark::to_core)
                    .collect::<Result<_, _>>()?,
            },
            BridgeSectionEditKind::Split => SectionEdit::Split {
                at,
                style: self.style.to_core(),
            },
            BridgeSectionEditKind::Style => SectionEdit::Style {
                at,
                style: self.style.to_core(),
            },
            BridgeSectionEditKind::Mark => SectionEdit::Mark {
                start: at,
                end: end()?,
                mark: mark()?,
            },
            BridgeSectionEditKind::Unmark => SectionEdit::Unmark {
                start: at,
                end: end()?,
                mark: mark()?,
            },
            BridgeSectionEditKind::Clear => SectionEdit::Clear {
                start: at,
                end: end()?,
            },
            BridgeSectionEditKind::Value => SectionEdit::Value {
                at,
                formula: self.text.clone(),
            },
            BridgeSectionEditKind::Indent => SectionEdit::Indent {
                at,
                level: self.level,
            },
            BridgeSectionEditKind::Append => SectionEdit::Append {
                style: self.style.to_core(),
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRun {
    pub text: String,
    pub marks: Vec<BridgeMark>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeParagraph {
    pub id: String,
    pub style: BridgeTextStyle,
    pub indent: u8,
    pub runs: Vec<BridgeRun>,
}

impl BridgeParagraph {
    pub(crate) fn of(paragraph: &Paragraph) -> Self {
        Self {
            id: paragraph.id.to_string(),
            style: BridgeTextStyle::of(paragraph.style),
            indent: paragraph.indent,
            runs: paragraph
                .runs
                .iter()
                .map(|run| BridgeRun {
                    text: run.text.clone(),
                    marks: run.marks.iter().map(BridgeMark::of).collect(),
                })
                .collect(),
        }
    }
}
