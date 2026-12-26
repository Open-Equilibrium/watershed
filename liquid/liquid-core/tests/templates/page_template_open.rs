use std::collections::BTreeMap;

use super::*;
use liquid_core::{Changed, Heard, Used};

type Place = (PageId, Option<BlockId>);

#[derive(Default)]
struct Held {
    shown: String,
    uses: Vec<Used>,
}

#[derive(Default)]
pub(super) struct Open {
    held: BTreeMap<Place, Held>,
}

fn views(w: &mut Workspace, page: &PageId) -> Vec<(ViewId, BlockId, BlockKind)> {
    let views = w.views(page, 0, usize::MAX).unwrap_or_default();
    views
        .into_iter()
        .map(|view| (view.id, view.block, view.kind))
        .collect()
}

fn read(w: &mut Workspace, (page, block): &Place) -> Held {
    let views = views(w, page);
    let Some(block) = block else {
        return Held {
            shown: format!("{views:?}"),
            uses: Vec::new(),
        };
    };
    match views.iter().find(|(_, known, _)| known == block) {
        Some((_, _, BlockKind::Section)) => Held {
            shown: format!("{:?}", w.section(page, block)),
            uses: Vec::new(),
        },
        Some((_, _, BlockKind::Calculation)) => {
            let read = w.calculation(page, block).unwrap().unwrap();
            Held {
                shown: format!("{:?}", read.lines),
                uses: read.uses,
            }
        }
        Some((_, _, BlockKind::Chart)) => {
            let read = w.chart(page, block).unwrap().unwrap();
            Held {
                shown: format!("{:?}", (read.setup, read.points, read.used_by)),
                uses: read.uses,
            }
        }
        _ => Held::default(),
    }
}

impl Open {
    pub(super) fn of(w: &mut Workspace, pages: &[PageId]) -> Self {
        let mut open = Self::default();
        for page in pages {
            open.open_page(w, page);
        }
        open
    }

    fn open_page(&mut self, w: &mut Workspace, page: &PageId) {
        let blocks: Vec<BlockId> = views(w, page).into_iter().map(|(_, id, _)| id).collect();
        self.held.retain(|(on, block), _| {
            on != page || block.as_ref().is_some_and(|block| blocks.contains(block))
        });
        let whole = (page.clone(), None);
        self.held.insert(whole.clone(), read(w, &whole));
        for block in blocks {
            let place = (page.clone(), Some(block));
            let held = self.held.entry(place);
            held.or_insert_with_key(|place| read(w, place));
        }
    }

    fn heard(&self) -> Heard {
        let mut heard = Heard::new();
        for ((page, block), held) in &self.held {
            let blocks = heard.entry(page.clone()).or_default();
            blocks.extend(block.clone());
            for used in &held.uses {
                if let Used::Block(page, block) = used {
                    heard.entry(page.clone()).or_default().insert(block.clone());
                }
            }
        }
        heard
    }

    pub(super) fn hear(&mut self, w: &mut Workspace, changed: &[Changed]) {
        let told = w.changed_on_shown(&self.heard(), changed);
        let told: Vec<&Changed> = changed.iter().chain(&told).collect();
        let hears = |place: &Place, held: &Held| {
            told.iter().any(|change| match change {
                Changed::Views(page) => *place == (page.clone(), None),
                Changed::Block(page, block) => {
                    *place == (page.clone(), Some(block.clone()))
                        || held
                            .uses
                            .contains(&Used::Block(page.clone(), block.clone()))
                }
                Changed::Table(table) => held.uses.contains(&Used::Table(table.clone())),
                _ => false,
            })
        };
        let again = self.held.iter().filter(|(place, held)| hears(place, held));
        let again: Vec<Place> = again.map(|(place, _)| place.clone()).collect();
        for place in &again {
            if place.1.is_none() {
                self.open_page(w, &place.0);
            }
        }
        for place in again {
            if self.held.contains_key(&place) {
                let held = read(w, &place);
                self.held.insert(place, held);
            }
        }
    }

    pub(super) fn check(&self, w: &mut Workspace, pages: &[PageId]) {
        let fresh = Self::of(w, pages);
        for (place, held) in &fresh.held {
            let shown = self.held.get(place).map(|held| &held.shown);
            assert_eq!(shown, Some(&held.shown), "{place:?}");
        }
        let held = self.held.keys().filter(|(page, _)| pages.contains(page));
        assert_eq!(held.count(), fresh.held.len());
    }
}
