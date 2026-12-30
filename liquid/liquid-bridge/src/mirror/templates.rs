use liquid_core::{PreviewTable, TemplateEntry, TemplatePreview};

use super::mirrors;
use crate::api::templates::{BridgePreviewTable, BridgeTemplateEntry, BridgeTemplatePreview};

mirrors! {
    (entry: TemplateEntry) -> BridgeTemplateEntry { id, title, icon, area, removed }
    (table: PreviewTable) -> BridgePreviewTable { name, fields, links }
    (preview: TemplatePreview) -> BridgeTemplatePreview {
        title, pages, templates, tables, apps, shared, automations,
    }
}
