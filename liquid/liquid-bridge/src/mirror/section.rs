use liquid_core::{Callout, NOT_COMPUTED, Paragraph, Run, SectionEdit, TextMark};

use super::{Mirror, mirrors};
use crate::api::section::{
    BridgeCallout, BridgeMark, BridgeMarkKind, BridgeParagraph, BridgeRun, BridgeSectionEdit,
    BridgeSectionEditKind,
};
use crate::given::{each, given, units};

mirrors! {
    (paragraph: Paragraph) -> BridgeParagraph { id, style, indent, callout, runs }
    (run: Run) -> BridgeRun { text, marks }
    (callout: Callout) -> BridgeCallout { kind, id }
}

impl BridgeCallout {
    pub(crate) fn to_core(&self) -> Result<Callout, String> {
        Ok(Callout {
            kind: self.kind,
            id: given(&self.id, "callout")?,
        })
    }
}

impl Mirror<BridgeMark> for TextMark {
    fn mirror(self) -> BridgeMark {
        let plain = |kind| BridgeMark {
            kind,
            url: None,
            formula: None,
            shown: None,
            problem: None,
        };
        match self {
            Self::Bold => plain(BridgeMarkKind::Bold),
            Self::Italic => plain(BridgeMarkKind::Italic),
            Self::Strike => plain(BridgeMarkKind::Strike),
            Self::Code => plain(BridgeMarkKind::Code),
            Self::Mention { target, shown } => BridgeMark {
                shown: Some(shown),
                url: Some(target),
                ..plain(BridgeMarkKind::Mention)
            },
            Self::Added => plain(BridgeMarkKind::Added),
            Self::Removed => plain(BridgeMarkKind::Removed),
            Self::Was => plain(BridgeMarkKind::Was),
            Self::Link(url) => BridgeMark {
                url: Some(url),
                ..plain(BridgeMarkKind::Link)
            },
            Self::Value { formula, shown, .. } => BridgeMark {
                formula: Some(formula),
                problem: shown.is_empty().then(|| NOT_COMPUTED.into()),
                shown: Some(shown),
                ..plain(BridgeMarkKind::Value)
            },
        }
    }
}

impl BridgeMark {
    pub(crate) fn to_core(&self) -> Result<TextMark, String> {
        Ok(match self.kind {
            BridgeMarkKind::Bold => TextMark::Bold,
            BridgeMarkKind::Italic => TextMark::Italic,
            BridgeMarkKind::Strike => TextMark::Strike,
            BridgeMarkKind::Code => TextMark::Code,
            BridgeMarkKind::Mention => TextMark::Mention {
                target: given(&self.url, "url")?,
                shown: self.shown.clone().unwrap_or_default(),
            },
            BridgeMarkKind::Link => TextMark::Link(given(&self.url, "url")?),
            BridgeMarkKind::Value => TextMark::Value {
                formula: given(&self.formula, "formula")?,
                shown: given(&self.shown, "shown")?,
                id: None,
            },
            BridgeMarkKind::Added | BridgeMarkKind::Removed | BridgeMarkKind::Was => {
                return Err("only a version shows this mark".into());
            }
        })
    }
}

impl BridgeSectionEdit {
    pub(crate) fn to_core(&self) -> Result<SectionEdit, String> {
        let at = units(self.at, "at")?;
        let end = || units(self.end, "end");
        let mark = || self.marks.first().ok_or("marks is empty")?.to_core();
        let text = || self.text.clone();
        let style = self.style.mirror();
        Ok(match self.kind {
            BridgeSectionEditKind::Splice => SectionEdit::Splice {
                at,
                delete: end()?.checked_sub(at).ok_or("end is before at")?,
                insert: text(),
            },
            BridgeSectionEditKind::Insert => SectionEdit::Insert {
                at,
                text: text(),
                marks: each(&self.marks, BridgeMark::to_core)?,
            },
            BridgeSectionEditKind::Split => SectionEdit::Split { at, style },
            BridgeSectionEditKind::Style => SectionEdit::Style { at, style },
            BridgeSectionEditKind::Append => SectionEdit::Append { style },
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
                formula: text(),
            },
            BridgeSectionEditKind::Indent => SectionEdit::Indent {
                at,
                level: self.level,
            },
            BridgeSectionEditKind::Callout => {
                let callout = self.callout.as_ref().map(BridgeCallout::to_core);
                let callout = callout.transpose()?;
                SectionEdit::Callout { at, callout }
            }
        })
    }
}
