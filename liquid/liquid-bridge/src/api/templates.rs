use super::replica::LiquidWorkspace;
use crate::given::given;
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplateEntry {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub area: Option<String>,
    pub removed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMissing {
    Agent,
    Project,
    Access,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePreviewTable {
    pub name: String,
    pub fields: i64,
    pub links: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplatePreview {
    pub title: String,
    pub pages: Vec<String>,
    pub templates: Vec<String>,
    pub tables: Vec<BridgePreviewTable>,
    pub apps: Vec<String>,
    pub shared: Vec<String>,
    pub automations: Vec<String>,
}

impl LiquidWorkspace {
    pub fn templates(&self) -> Result<Vec<BridgeTemplateEntry>, String> {
        self.ask(|workspace| workspace.templates())
            .map(Mirror::mirror)
    }

    pub fn template_preview(&self, template: String) -> Result<BridgeTemplatePreview, String> {
        let template = given(&template, "template")?;
        self.ask(|workspace| workspace.template_preview(&template))
            .map(Mirror::mirror)
    }
}
