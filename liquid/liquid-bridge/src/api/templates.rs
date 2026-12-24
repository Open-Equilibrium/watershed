use super::database::{BridgeLayout, BridgeOption};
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
pub struct BridgePreviewView {
    pub name: String,
    pub layout: Option<BridgeLayout>,
    pub by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePreviewAutomation {
    pub name: String,
    pub missing: Vec<BridgeMissing>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePreviewColumn {
    pub option: BridgeOption,
    pub cards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplatePreview {
    pub title: String,
    pub about: String,
    pub pages: Vec<String>,
    pub templates: Vec<String>,
    pub tables: Vec<BridgePreviewTable>,
    pub shared: Vec<String>,
    pub views: Vec<BridgePreviewView>,
    pub automations: Vec<BridgePreviewAutomation>,
    pub board: Vec<BridgePreviewColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplateChoice {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub app: bool,
    pub rows: i64,
    pub own: bool,
    pub always: bool,
    pub elsewhere: i64,
    pub under: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplateChoices {
    pub pages: Vec<String>,
    pub parts: Vec<BridgeTemplateChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCopiedPart {
    pub id: String,
    pub app: bool,
    pub rows: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCopied {
    pub pages: bool,
    pub parts: Vec<BridgeCopiedPart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplateAutomation {
    pub name: String,
    pub stays_for: Option<String>,
    pub for_rows: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTemplateAlong {
    pub automations: Vec<BridgeTemplateAutomation>,
    pub templates: Vec<String>,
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

    pub fn tables_showing(&self, template: String) -> Result<Vec<String>, String> {
        let template = given(&template, "template")?;
        self.ask(|workspace| workspace.tables_showing(&template))
            .map(Mirror::mirror)
    }

    pub fn template_outgrown(&self, template: String) -> Result<bool, String> {
        let template = given(&template, "template")?;
        self.ask(|workspace| workspace.outgrown(&template))
    }

    pub fn template_choices(&self, page: String) -> Result<BridgeTemplateChoices, String> {
        let page = given(&page, "page")?;
        self.ask(|workspace| workspace.template_choices(&page))
            .map(Mirror::mirror)
    }

    pub fn template_along(
        &self,
        page: String,
        copied: BridgeCopied,
    ) -> Result<BridgeTemplateAlong, String> {
        let page = given(&page, "page")?;
        let copied = copied.to_core()?;
        self.ask(|workspace| workspace.template_along(&page, &copied))
            .map(Mirror::mirror)
    }
}
