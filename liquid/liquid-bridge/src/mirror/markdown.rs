use liquid_core::{Export, LeftOut, MarkdownItem, MarkdownLine, TextMark};

use super::{Mirror, mirrors};
use crate::api::markdown::{BridgeExport, BridgeLeftOut, BridgePasted, BridgePastedKind};
use crate::api::section::{BridgeCallout, BridgeMark, BridgeParagraph, BridgeRun};
use crate::api::workspace::BridgeTextStyle;
use crate::given::each;

mirrors! {
    (export: Export) -> BridgeExport { files, left_out }
    (left: LeftOut) -> BridgeLeftOut { kind, name }
    (line: MarkdownLine) -> BridgeParagraph { id: String::new(), style, indent, callout, runs }
    (run: (String, Vec<TextMark>)) -> BridgeRun { text: run.0, marks: run.1.mirror() }
}

impl BridgeParagraph {
    pub(crate) fn to_line(&self) -> Result<MarkdownLine, String> {
        Ok(MarkdownLine {
            style: self.style.mirror(),
            indent: self.indent,
            callout: (self.callout.as_ref().map(BridgeCallout::to_core)).transpose()?,
            runs: each(&self.runs, |run| {
                Ok((run.text.clone(), each(&run.marks, BridgeMark::to_core)?))
            })?,
        })
    }
}

pub(crate) fn pasted(items: Vec<MarkdownItem>) -> Vec<BridgePasted> {
    let block = |kind, language, text| BridgePasted {
        kind,
        paragraph: BridgeParagraph {
            id: String::new(),
            style: BridgeTextStyle::Paragraph,
            indent: 0,
            callout: None,
            runs: Vec::new(),
        },
        language,
        text,
        source: None,
        closed: true,
    };
    items
        .into_iter()
        .filter_map(|item| match item {
            MarkdownItem::Line(line) => Some(BridgePasted {
                paragraph: line.mirror(),
                ..block(BridgePastedKind::Paragraph, String::new(), String::new())
            }),
            MarkdownItem::Code {
                language,
                text,
                closed,
            } => Some(BridgePasted {
                closed,
                ..block(BridgePastedKind::Code, language, text)
            }),
            MarkdownItem::Math(text) => Some(block(BridgePastedKind::Math, String::new(), text)),
            MarkdownItem::Table(rows) => {
                let rows: Vec<_> = rows.iter().map(|row| row.join("\t")).collect();
                let text = rows.join("\n");
                Some(block(BridgePastedKind::Table, String::new(), text))
            }
            MarkdownItem::Image { path, alt } => Some(BridgePasted {
                source: Some(path),
                ..block(BridgePastedKind::Image, String::new(), alt)
            }),
            MarkdownItem::Break => None,
        })
        .collect()
}
