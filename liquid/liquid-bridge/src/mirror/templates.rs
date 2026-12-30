use liquid_core::{PreviewTable, TemplatePreview};

use super::mirrors;
use crate::api::templates::{BridgePreviewTable, BridgeTemplatePreview};

mirrors! {
    (table: PreviewTable) -> BridgePreviewTable { name, fields, links }
    (preview: TemplatePreview) -> BridgeTemplatePreview {
        title, pages, templates, tables, apps, shared, automations,
    }
}
