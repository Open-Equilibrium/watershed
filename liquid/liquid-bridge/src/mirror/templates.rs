use liquid_core::{Missing, PreviewTable, TemplateEntry, TemplatePreview};

use super::{mirrors, same_kinds};
use crate::api::templates::{
    BridgeMissing, BridgePreviewTable, BridgeTemplateEntry, BridgeTemplatePreview,
};

same_kinds! {
    BridgeMissing = Missing { Agent, Project, Access }
}

mirrors! {
    (entry: TemplateEntry) -> BridgeTemplateEntry { id, title, icon, area, removed }
    (table: PreviewTable) -> BridgePreviewTable { name, fields, links }
    (preview: TemplatePreview) -> BridgeTemplatePreview {
        title, pages, templates, tables, apps, shared, automations,
    }
}
