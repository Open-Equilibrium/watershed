use std::sync::Mutex;

use flutter_rust_bridge::frb;
use liquid_core::{
    GrowingMarkdown, MarkdownFile, MarkdownItem, chat_blocks, chat_task_markers,
    clipboard_markdown as copied, pasted_markdown as pasted,
};

use super::replica::LiquidWorkspace;
use super::section::BridgeParagraph;
use super::workspace::BridgeBlockKind;
use crate::given::{each, known};
use crate::import::imported;
use crate::mirror::Mirror;
use crate::mirror::markdown::pasted as items;
use crate::state::locked;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLeftOut {
    pub kind: BridgeBlockKind,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeExport {
    pub files: Vec<MarkdownFile>,
    pub left_out: Vec<BridgeLeftOut>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePastedKind {
    Paragraph,
    Code,
    Math,
    Table,
    Image,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePasted {
    pub kind: BridgePastedKind,
    pub paragraph: BridgeParagraph,
    pub language: String,
    pub text: String,
    pub source: Option<String>,
    #[frb(default = true)]
    pub closed: bool,
}

#[flutter_rust_bridge::frb(sync)]
pub fn markdown_of(paragraphs: Vec<BridgeParagraph>) -> Result<(String, String), String> {
    Ok(copied(
        each(&paragraphs, BridgeParagraph::to_line)?
            .into_iter()
            .map(MarkdownItem::Line)
            .collect(),
    ))
}

#[flutter_rust_bridge::frb(sync)]
pub fn pasted_markdown(text: String, ours: bool) -> Vec<BridgePasted> {
    items(pasted(&text, ours))
}

#[flutter_rust_bridge::frb(sync)]
pub fn chat_markdown(text: String) -> Vec<BridgePasted> {
    items(chat_blocks(&text))
}

#[flutter_rust_bridge::frb(sync)]
pub fn chat_markdown_tasks(text: String) -> Vec<u32> {
    chat_task_markers(&text)
        .into_iter()
        .filter_map(|at| u32::try_from(at).ok())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMarkdownPatch {
    pub at: u32,
    pub removed: u32,
    pub blocks: Vec<BridgePasted>,
}

#[flutter_rust_bridge::frb(opaque)]
pub struct BridgeGrowingMarkdown(Mutex<GrowingMarkdown>);

impl BridgeGrowingMarkdown {
    #[flutter_rust_bridge::frb(sync)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Mutex::new(GrowingMarkdown::default()))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn add(&self, piece: String) -> Vec<BridgeMarkdownPatch> {
        let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
        locked(&self.0)
            .add(&piece)
            .into_iter()
            .map(|patch| BridgeMarkdownPatch {
                at: count(patch.at),
                removed: count(patch.removed),
                blocks: items(patch.items),
            })
            .collect()
    }
}

const NO_PAGE: &str = "page is no page id";

impl LiquidWorkspace {
    pub fn import_markdown(
        &self,
        area: String,
        parent: Option<String>,
        paths: Vec<String>,
    ) -> Result<String, String> {
        let area = known(&area, "area is no area id")?;
        let parent = parent.map(|parent| known(&parent, "parent is no page id"));
        let under = (area, parent.transpose()?);
        imported(&self.import_paths(under, &paths)?).ok_or_else(|| "the import made no Page".into())
    }

    pub fn markdown_of_views(
        &self,
        page: String,
        first: String,
        last: String,
    ) -> Result<(String, String), String> {
        let page = known(&page, NO_PAGE)?;
        let first = known(&first, "first is no Block id")?;
        let last = known(&last, "last is no Block id")?;
        self.ask(|workspace| workspace.markdown_of_views(&page, &first, &last))
    }

    pub fn export_markdown(&self, page: String, subpages: bool) -> Result<BridgeExport, String> {
        let page = known(&page, NO_PAGE)?;
        self.ask(|workspace| workspace.export_markdown(&page, subpages))
            .map(Mirror::mirror)
    }
}
