use std::collections::BTreeSet;

use crate::automation::Step;
use crate::liquid_template::Shipped;
use crate::model;
use crate::store::Store;
use crate::template::{Copied, Names};
use crate::template_read::Chosen;
use crate::workspace::Workspace;
use crate::{AutomationSetup, Document, Error, PageId};

#[derive(Default)]
pub(crate) struct Brought {
    pub(crate) pages: Vec<PageId>,
    pub(crate) roots: Vec<(PageId, Option<PageId>)>,
    pub(crate) with: Copied,
    asked: Vec<(PageId, PageId)>,
}

impl Brought {
    pub(crate) fn nothing(with: &Copied) -> Self {
        Self {
            with: with.clone(),
            ..Self::default()
        }
    }

    pub(crate) fn under(&self, page: &PageId) -> Option<&Option<PageId>> {
        let found = self.roots.iter().find(|(root, _)| root == page);
        found.map(|(_, under)| under)
    }

    pub(crate) fn name(&self, chosen: &Chosen, names: &mut Names) {
        for (asked, page) in &self.asked {
            let copy = chosen.copy_of(page).unwrap_or(page.as_str());
            if names.knows(copy) {
                let new = names.of(copy);
                names.set(asked.as_str(), &new);
            }
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn encloses(
        &mut self,
        template: &PageId,
        owner: Option<&PageId>,
    ) -> Result<bool, Error> {
        let mut at = owner.cloned();
        let mut seen = Vec::new();
        while let Some(owner) = at.filter(|owner| !seen.contains(owner)) {
            if owner == *template {
                return Ok(true);
            }
            let area = self.area_of(&owner)?;
            let doc = self.doc(&Document::Area(area))?;
            at = match model::page(doc, owner.as_str()).and_then(|entry| entry.parent) {
                Some(parent) => self.template_of(&parent)?,
                None => None,
            };
            seen.push(owner);
        }
        Ok(false)
    }

    pub(crate) fn page_templates(
        &mut self,
        setup: &AutomationSetup,
    ) -> Result<Vec<(PageId, PageId)>, Error> {
        let mut found = Vec::new();
        for step in &setup.steps {
            let Step::CreatePage { template, .. } = &step.act else {
                continue;
            };
            match self.template_origin(template) {
                Ok(Shipped::Page(page)) if self.page_lives(&page)? => {
                    found.push((template.clone(), page));
                }
                Ok(_) | Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(found)
    }

    pub(crate) fn brought_templates(
        &mut self,
        pages: &[PageId],
        with: &Copied,
    ) -> Result<Brought, Error> {
        let mut found = Brought::nothing(with);
        loop {
            let chosen = self.chosen(&pages[0], &found.with)?;
            let mut more = false;
            let mut wanted = Vec::new();
            for (automation, stays) in self.automations_copied(&chosen)? {
                if stays.is_none() {
                    let by = automation.template.clone();
                    let used = self.page_templates(&automation.setup)?.into_iter();
                    wanted.extend(used.map(|(asked, page)| (asked, page, by.clone())));
                }
            }
            for (asked, page, by) in wanted {
                let here = |known: &str| {
                    let mut all = pages.iter().chain(&found.pages);
                    all.any(|page| page.as_str() == known)
                };
                let copied = here(page.as_str()) || chosen.copy_of(&page).is_some_and(here);
                if !copied && !self.refers_to_copied(&page, pages, &found, &chosen)? {
                    continue;
                }
                if asked != page && !found.asked.iter().any(|(known, _)| *known == asked) {
                    found.asked.push((asked, page.clone()));
                }
                if copied {
                    continue;
                }
                let own = self.brought(&page)?;
                let area = self.area_of(&page)?;
                found.pages.extend(self.branch(&area, &page)?);
                let by = by.filter(|by| found.under(by).is_some() || pages[1..].contains(by));
                found.roots.push((page, by));
                found.with.add(&own);
                more = true;
            }
            if !more {
                return Ok(found);
            }
        }
    }

    fn refers_to_copied(
        &mut self,
        template: &PageId,
        pages: &[PageId],
        found: &Brought,
        chosen: &Chosen,
    ) -> Result<bool, Error> {
        let mut copied: BTreeSet<&str> = pages.iter().map(PageId::as_str).collect();
        copied.extend(
            chosen
                .origins()
                .filter(|(_, copy)| pages.iter().any(|page| page.as_str() == *copy))
                .map(|(origin, _)| origin),
        );
        copied.extend(chosen.all.iter().map(|(table, _)| table.as_str()));
        copied.extend(found.with.apps.iter().map(|app| app.part.as_str()));
        let own = self.brought(template)?;
        let area = self.area_of(template)?;
        let branch = self.branch(&area, template)?;
        let outside = self.outside_of(&area, &branch, &own)?;
        Ok(outside.iter().any(|id| copied.contains(id.as_str())))
    }
}
