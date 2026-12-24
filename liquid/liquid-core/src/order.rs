use std::collections::HashMap;
use std::sync::Arc;

use automerge::AutoCommit;

use crate::model::{self, APP, BLOCK, BLOCKS, KIND, Siblings, TABLE, TILE, TITLE, VIEWS};
use crate::sort_key::{Gone, Ordered, Spot, order};
use crate::{BlockId, BlockKind, Error, Place, Tab, Tile, View, ViewId};

pub(crate) struct Placed {
    sort: String,
    view: View,
}

impl Placed {
    fn read(
        doc: &AutoCommit,
        blocks: &HashMap<String, BlockKind>,
        entry: &model::Entry,
    ) -> Option<Self> {
        let mut tabs = Vec::new();
        let mut joined = None;
        let (block, kind) = match entry.get(TABLE) {
            Some(table) => {
                if let Some(view) = model::live(doc, VIEWS, &entry.id) {
                    tabs = crate::tab::read(doc, &view, &entry.id);
                    joined = crate::joined::read(doc, &view).map(Arc::new);
                }
                (table, BlockKind::Database)
            }
            None => match entry.get(APP) {
                Some(app) => (app, BlockKind::App),
                None => entry
                    .get(BLOCK)
                    .and_then(|block| Some((block, blocks.get(block)?.clone())))?,
            },
        };
        Some(Self {
            sort: entry.sort().unwrap_or_default().to_string(),
            view: View {
                id: ViewId::stored(&entry.id),
                block: BlockId::stored(block),
                title: entry.get(TITLE).unwrap_or_default().to_string(),
                kind,
                tabs,
                joined,
                tile: stored(entry.get(TILE)),
            },
        })
    }
}

impl Ordered for Placed {
    fn spot(&self) -> Spot<'_> {
        (Some(&self.sort), self.view.id.as_str())
    }
}

pub(crate) struct Order {
    placed: Vec<Placed>,
    gone: Vec<Gone>,
}

impl Order {
    pub(crate) fn read(doc: &AutoCommit) -> Self {
        let blocks: HashMap<String, BlockKind> = model::sorted(doc, BLOCKS)
            .into_iter()
            .map(|entry| match BlockKind::of(entry.get(KIND)) {
                BlockKind::Database => (entry.id.clone(), BlockKind::Unknown("database".into())),
                kind => (entry.id.clone(), kind),
            })
            .collect();
        let Siblings { living, mut gone } = Siblings::of(doc, VIEWS);
        let mut placed = Vec::with_capacity(living.len());
        for entry in living {
            match Placed::read(doc, &blocks, &entry) {
                Some(shown) => placed.push(shown),
                None => gone.extend(entry.gone()),
            }
        }
        gone.sort_by(order);
        Self { placed, gone }
    }

    pub(crate) fn key_after(&self, after: Option<&ViewId>) -> Result<String, Error> {
        let place = after.map_or(Place::First, Place::After);
        crate::sort_key::at(&self.placed, &self.gone, place.map(ViewId::as_str))
    }

    pub(crate) fn insert(&mut self, sort: String, view: View) {
        let added = Placed { sort, view };
        let above = |placed: &Placed| order(placed, &added).is_lt();
        let index = self.placed.partition_point(above);
        self.placed.insert(index, added);
    }

    pub(crate) fn remove(&mut self, view: &ViewId) {
        if let Some(Placed { sort, view }) = self.lift(view)
            && !sort.is_empty()
        {
            let gone = (sort, view.id.to_string());
            let above = |known: &Gone| order(known, &gone).is_lt();
            let index = self.gone.partition_point(above);
            self.gone.insert(index, gone);
        }
    }

    pub(crate) fn lift(&mut self, view: &ViewId) -> Option<Placed> {
        self.position(view).map(|index| self.placed.remove(index))
    }

    pub(crate) fn shows(&self, block: &BlockId, besides: &ViewId) -> bool {
        self.placed
            .iter()
            .any(|placed| &placed.view.block == block && &placed.view.id != besides)
    }

    pub(crate) fn view(&self, view: &ViewId) -> Option<&View> {
        self.position(view).map(|index| &self.placed[index].view)
    }

    pub(crate) fn above(&self, view: &ViewId) -> Option<&View> {
        let index = self.position(view)?;
        index.checked_sub(1).map(|above| &self.placed[above].view)
    }

    pub(crate) fn set_block(&mut self, view: &ViewId, block: &BlockId) {
        if let Some(index) = self.position(view) {
            self.placed[index].view.block = block.clone();
        }
    }

    pub(crate) fn set_title(&mut self, view: &ViewId, title: &str) {
        if let Some(index) = self.position(view) {
            self.placed[index].view.title = title.to_string();
        }
    }

    pub(crate) fn set_tile(&mut self, view: &ViewId, tile: Option<Tile>) {
        if let Some(index) = self.position(view) {
            self.placed[index].view.tile = tile;
        }
    }

    pub(crate) fn below(&self, view: &ViewId) -> Option<&View> {
        let index = self.position(view)?;
        self.placed.get(index + 1).map(|below| &below.view)
    }

    pub(crate) fn run(&self, first: &ViewId, last: &ViewId) -> Option<Vec<View>> {
        let (from, to) = (self.position(first)?, self.position(last)?);
        (from <= to).then(|| {
            self.placed[from..=to]
                .iter()
                .map(|placed| placed.view.clone())
                .collect()
        })
    }

    pub(crate) fn set_tabs(&mut self, view: &ViewId, tabs: Vec<Tab>) {
        if let Some(index) = self.position(view) {
            self.placed[index].view.tabs = tabs;
        }
    }

    pub(crate) fn set_joined(&mut self, view: &ViewId, joined: Option<Arc<crate::Joined>>) {
        if let Some(index) = self.position(view) {
            self.placed[index].view.joined = joined;
        }
    }

    pub(crate) fn set_kind(&mut self, block: &BlockId, kind: BlockKind) {
        for placed in &mut self.placed {
            if &placed.view.block == block {
                placed.view.kind = kind.clone();
            }
        }
    }

    pub(crate) fn placed_views(&self) -> impl Iterator<Item = &View> {
        self.placed.iter().map(|placed| &placed.view)
    }

    pub(crate) fn arranged(&self) -> bool {
        self.placed.iter().any(|placed| placed.view.tile.is_some())
    }

    pub(crate) fn len(&self) -> usize {
        self.placed.len()
    }

    pub(crate) fn window(&self, start: usize, limit: usize) -> Vec<View> {
        self.placed
            .iter()
            .skip(start)
            .take(limit)
            .map(|placed| placed.view.clone())
            .collect()
    }

    fn position(&self, view: &ViewId) -> Option<usize> {
        self.placed
            .iter()
            .position(|placed| &placed.view.id == view)
    }
}

fn stored<T: serde::de::DeserializeOwned>(json: Option<&str>) -> Option<T> {
    serde_json::from_str(json?).ok()
}

#[cfg(test)]
mod tests {
    use automerge::ActorId;

    use super::Order;
    use crate::model::{self, BLOCK, BLOCKS, KIND, SORT, VIEWS};

    fn ordered(blocks: &[(&str, &str, &str)]) -> Order {
        let mut doc = crate::root_map::document(crate::root_map::PAGE, &ActorId::random());
        for &(block, kind, sort) in blocks {
            model::insert(&mut doc, BLOCKS, block, &[(KIND, kind)]).unwrap();
            let view = format!("v-{block}");
            model::insert(&mut doc, VIEWS, &view, &[(BLOCK, block), (SORT, sort)]).unwrap();
        }
        Order::read(&doc)
    }

    fn blocks(order: &Order) -> Vec<&str> {
        order
            .placed
            .iter()
            .map(|placed| placed.view.block.as_str())
            .collect()
    }

    #[test]
    fn an_unknown_kind_keeps_its_view_and_an_unusable_key_orders_as_no_key() {
        let over = format!("a0{}", "z".repeat(crate::sort_key::MAX_KEY));
        let mut order = ordered(&[
            ("b1", "section", "a0"),
            ("b2", "later", "a1"),
            ("b3", "section", &over),
        ]);
        assert_eq!(blocks(&order), ["b3", "b1", "b2"]);
        assert_eq!(order.placed[1].view.kind, crate::BlockKind::Section);
        assert_eq!(
            order.placed[2].view.kind,
            crate::BlockKind::Unknown("later".into())
        );
        let mut added = order.placed[1].view.clone();
        added.block = crate::BlockId::stored("b4");
        order.insert("a0V".to_owned(), added);
        assert_eq!(blocks(&order), ["b3", "b1", "b4", "b2"]);
    }
}
