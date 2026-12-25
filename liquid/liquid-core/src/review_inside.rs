use std::collections::{HashMap, HashSet};

use crate::model::{self, PAGES, TABLES};
use crate::review_stand::Path;
use crate::review_work::{Place, WorkedOn, is_agent, page_of};
use crate::revision::batch_after;
use crate::revision_undo::left_standing;
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Action, ActionId, Actor, AreaId, Document, Error, PageId};

pub(crate) struct Brought {
    pub(crate) from: ActionId,
    pub(crate) by: Actor,
    pub(crate) under: Vec<PageId>,
}

pub(crate) fn documents_of(page: &PageId) -> [Place; 2] {
    let documents = [
        Document::Page(page.clone()),
        Document::Comments(page.clone()),
    ];
    documents.map(|document| (document, Path::new()))
}

fn entry(area: &AreaId, map: &str, id: &str) -> Place {
    let path = [map, id].map(str::to_owned).into();
    (Document::Area(area.clone()), path)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn inside(
        &mut self,
        action: &Action,
        (document, on, path): (&Document, WorkedOn, &Path),
    ) -> Result<(Vec<Place>, Vec<Brought>), Error> {
        let mut within = Vec::new();
        let mut brought = Vec::new();
        let (area, root) = match (document, on) {
            (Document::Area(area), WorkedOn::Page) => (area.clone(), page_of(on, path)),
            (_, WorkedOn::Area) => (AreaId::stored(&path[1]), None),
            _ => return Ok((within, brought)),
        };
        let pages = match &root {
            Some(root) => match self.branch(&area, root) {
                Err(Error::NotFound) => return Ok((within, brought)),
                pages => pages?.split_off(1),
            },
            None => {
                within.push((Document::Area(area.clone()), Path::new()));
                for table in self.every_table()?.into_iter().filter(|on| on.area == area) {
                    let path = [TABLES, table.id.as_str()].map(str::to_owned).into();
                    within.push((Document::Workspace, path));
                    within.push((Document::Table(table.id), Path::new()));
                }
                let pages = self.pages(&area)?.into_iter();
                pages.map(|page| page.id).collect()
            }
        };
        let doc = self.doc(&Document::Area(area.clone()))?;
        let entries = model::pages(doc).into_iter();
        let above = entries.filter_map(|page| Some((page.id, page.parent?)));
        let above: HashMap<PageId, PageId> = above.collect();
        for source in self.sources(&area)? {
            let parent = source.parent.as_ref();
            let is_inside =
                parent.is_some_and(|on| pages.contains(on) || root.as_ref() == Some(on));
            if is_inside || root.is_none() {
                within.push(entry(&area, SOURCES, source.id.as_str()));
                within.push((Document::Source(source.id), Path::new()));
            }
        }
        for page in pages {
            within.push(entry(&area, PAGES, page.as_str()));
            within.extend(documents_of(&page));
            let mut under = vec![page.clone()];
            while let Some(next) = under.last().and_then(|last| above.get(last)) {
                if Some(next) == root.as_ref() || under.contains(next) {
                    break;
                }
                under.push(next.clone());
            }
            for (from, by) in self.people_before(&page, action)? {
                let under = under.clone();
                brought.push(Brought { from, by, under });
            }
        }
        Ok((within, brought))
    }

    fn people_before(
        &mut self,
        page: &PageId,
        action: &Action,
    ) -> Result<Vec<(ActionId, Actor)>, Error> {
        let documents = [Document::Page(page.clone())];
        let mut all: Vec<Action> = Vec::new();
        loop {
            let before = all.last().map(|action| action.id.clone());
            let limit = batch_after(all.len());
            let batch = self.store.history_of(&documents, before.as_ref(), limit)?;
            if batch.is_empty() {
                break;
            }
            all.extend(batch);
        }
        let standing: HashSet<ActionId> = left_standing(&all).into_iter().cloned().collect();
        let older = all.into_iter().skip_while(|known| known.at >= action.at);
        let older = older.filter(|known| standing.contains(&known.id));
        let people = older.map(|known| (known.id, known.approver.unwrap_or(known.actor)));
        Ok(people.filter(|(_, by)| !is_agent(by)).collect())
    }
}
