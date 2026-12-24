use liquid_core::{
    Copied, CopiedPart, Missing, PreviewTable, PreviewView, SelectOption, Stays, TemplateAlong,
    TemplateAutomation, TemplateChoice, TemplateChoices, TemplateEntry, TemplatePreview,
};

use super::{mirrors, same_kinds};
use crate::api::templates::{
    BridgeCopied, BridgeMissing, BridgePreviewAutomation, BridgePreviewColumn, BridgePreviewTable,
    BridgePreviewView, BridgeTemplateAlong, BridgeTemplateAutomation, BridgeTemplateChoice,
    BridgeTemplateChoices, BridgeTemplateEntry, BridgeTemplatePreview,
};
use crate::given::given;

same_kinds! {
    BridgeMissing = Missing { Agent, Project, Access }
}

mirrors! {
    (entry: TemplateEntry) -> BridgeTemplateEntry { id, title, icon, area, removed }
    (table: PreviewTable) -> BridgePreviewTable { name, fields, links }
    (view: PreviewView) -> BridgePreviewView { name, layout, by }
    (automation: (String, Vec<Missing>)) -> BridgePreviewAutomation {
        name: automation.0,
        missing: automation.1.mirror(),
    }
    (column: (SelectOption, Vec<String>)) -> BridgePreviewColumn {
        option: column.0.mirror(),
        cards: column.1,
    }
    (preview: TemplatePreview) -> BridgeTemplatePreview {
        title, about, pages, templates, tables, shared, views, automations, board,
    }
    (choice: TemplateChoice) -> BridgeTemplateChoice {
        id: choice.part.mirror(),
        name, icon, app, rows, own, always, elsewhere, under,
    }
    (choices: TemplateChoices) -> BridgeTemplateChoices { pages, parts }
    (automation: TemplateAutomation) -> BridgeTemplateAutomation {
        name: automation.name,
        for_rows: matches!(automation.stays, Some(Stays::RowsStay(_))),
        stays_for: automation.stays.map(|stays| match stays {
            Stays::TableStays(table) | Stays::RowsStay(table) => table,
        }),
    }
    (along: TemplateAlong) -> BridgeTemplateAlong { automations, templates }
}

impl BridgeCopied {
    pub(crate) fn to_core(&self) -> Result<Copied, String> {
        let mut copied = Copied {
            pages: self.pages,
            ..Copied::default()
        };
        for given_part in &self.parts {
            let list = match given_part.app {
                true => &mut copied.apps,
                false => &mut copied.tables,
            };
            list.push(CopiedPart {
                part: given(&given_part.id, "part")?,
                rows: given_part.rows,
            });
        }
        Ok(copied)
    }
}
