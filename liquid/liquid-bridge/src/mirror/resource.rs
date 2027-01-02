use liquid_core::{AreaId, BlockId, Changed, PageId, SourceId, Used};

use super::Mirror;
use crate::api::workspace::{BridgeResource, BridgeResourceKind as Kind};
use crate::given::given;

impl Mirror<BridgeResource> for Used {
    fn mirror(self) -> BridgeResource {
        match self {
            Self::Table(table) => BridgeResource::new(Kind::Table, None, None, Some(table)),
            Self::Block(page, block) => {
                BridgeResource::new(Kind::Block, None, Some(page), Some(block))
            }
            Self::Source(source) => BridgeResource::of_source(&source),
            Self::Minute => BridgeResource::all_of(Kind::Minute),
            Self::Today => BridgeResource::all_of(Kind::Today),
        }
    }
}

impl BridgeResource {
    fn new(kind: Kind, area: Option<AreaId>, page: Option<PageId>, block: Option<BlockId>) -> Self {
        Self {
            kind,
            area: area.mirror(),
            page: page.mirror(),
            block: block.mirror(),
        }
    }

    fn of_source(source: &SourceId) -> Self {
        Self {
            block: Some(source.to_string()),
            ..Self::new(Kind::Source, None, None, None)
        }
    }

    pub(crate) fn all_of(kind: Kind) -> Self {
        Self::new(kind, None, None, None)
    }

    pub(crate) fn normalized(&self) -> Result<Self, String> {
        if self.kind == Kind::Source {
            return given(&self.block, "source").map(|source| Self::of_source(&source));
        }
        let area = || given(&self.area, "area").map(Some);
        let page = || given(&self.page, "page").map(Some);
        let block = || given(&self.block, "block").map(Some);
        let (area, page, block) = match self.kind {
            Kind::Pages => (area()?, None, None),
            Kind::Views | Kind::Comments | Kind::Outline | Kind::LinkedFrom => {
                (None, page()?, None)
            }
            Kind::Block => (None, page()?, block()?),
            Kind::Table if self.block.is_none() => (None, None, None),
            Kind::Table | Kind::App => (None, None, block()?),
            Kind::Workspace
            | Kind::Areas
            | Kind::Tables
            | Kind::Apps
            | Kind::Automations
            | Kind::Starts
            | Kind::Asks
            | Kind::LocalModel
            | Kind::Roles
            | Kind::Proposals
            | Kind::Templates
            | Kind::History
            | Kind::Reviews
            | Kind::Capabilities
            | Kind::Minute
            | Kind::Today
            | Kind::Source => (None, None, None),
        };
        Ok(Self::new(self.kind, area, page, block))
    }

    pub(crate) fn of(changed: &Changed) -> Self {
        let (kind, area, page, block) = match changed {
            Changed::Workspace => (Kind::Workspace, None, None, None),
            Changed::Areas => (Kind::Areas, None, None, None),
            Changed::Pages(area) => (Kind::Pages, Some(area), None, None),
            Changed::PageTitle(area, page) => (Kind::Pages, Some(area), Some(page), None),
            Changed::Views(page) => (Kind::Views, None, Some(page), None),
            Changed::Block(page, block) => (Kind::Block, None, Some(page), Some(block)),
            Changed::Comments(page, _) => (Kind::Comments, None, Some(page), None),
            Changed::LinkedFrom(page) => (Kind::LinkedFrom, None, Some(page), None),
            Changed::Tables => (Kind::Tables, None, None, None),
            Changed::Table(table) => (Kind::Table, None, None, Some(table)),
            Changed::Apps => (Kind::Apps, None, None, None),
            Changed::App(app) => (Kind::App, None, None, Some(app)),
            Changed::Automations => (Kind::Automations, None, None, None),
            Changed::Starts => (Kind::Starts, None, None, None),
            Changed::Asks => (Kind::Asks, None, None, None),
            Changed::Roles => (Kind::Roles, None, None, None),
            Changed::Proposals => (Kind::Proposals, None, None, None),
            Changed::Templates => (Kind::Templates, None, None, None),
            Changed::Reviews => (Kind::Reviews, None, None, None),
            Changed::Capabilities => (Kind::Capabilities, None, None, None),
            Changed::Today => (Kind::Today, None, None, None),
            Changed::Source(source) => return Self::of_source(source),
        };
        Self::new(kind, area.cloned(), page.cloned(), block.cloned())
    }

    pub(crate) fn outline(page: &PageId) -> Self {
        Self::new(Kind::Outline, None, Some(page.clone()), None)
    }

    pub(crate) fn tree(&self) -> Self {
        let page = self.page.clone().filter(|_| self.kind != Kind::Pages);
        Self {
            page,
            ..self.clone()
        }
    }

    pub(crate) fn page(&self) -> Option<&str> {
        let held = matches!(self.kind, Kind::Views | Kind::Block | Kind::Comments);
        self.page.as_deref().filter(|_| held)
    }

    pub(crate) fn table(&self) -> Option<&str> {
        self.block.as_deref().filter(|_| self.kind == Kind::Table)
    }

    pub(crate) fn source(&self) -> Option<&str> {
        self.block.as_deref().filter(|_| self.kind == Kind::Source)
    }
}
