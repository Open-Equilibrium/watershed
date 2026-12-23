use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

use crate::liquid_template::Shipped;
use crate::model;
use crate::row_page::id_of;
use crate::store::Store;
use crate::template::Copied;
use crate::template_read::{Chosen, Threads};
use crate::workspace::Workspace;
use crate::{AutomationSetup, BlockId, BlockKind, Document, Error, PageId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Becomes {
    Page(Option<PageId>),
    Template(Option<PageId>),
    Same(PageId),
    Alone,
}

impl Becomes {
    fn within(&self) -> Option<&PageId> {
        match self {
            Self::Page(within) | Self::Template(within) => within.as_ref(),
            Self::Same(template) => Some(template),
            Self::Alone => None,
        }
    }
}

pub(crate) struct Node {
    pub(crate) root: PageId,
    pub(crate) near: bool,
    pub(crate) pages: Vec<PageId>,
    pub(crate) parts: Copied,
    refers: BTreeSet<String>,
    leans: Vec<(String, PageId)>,
    uses: Vec<PageId>,
    things: HashSet<String>,
}

#[derive(Default)]
pub(crate) struct Nodes(HashMap<PageId, Rc<Node>>);

pub(crate) struct Plan {
    pub(crate) pages: Vec<PageId>,
    pub(crate) with: Copied,
    pub(crate) brought: Vec<Rc<Node>>,
    pub(crate) again: Option<Rc<Node>>,
    pub(crate) moves_root: bool,
    apart: Vec<Rc<Node>>,
    means: HashMap<PageId, PageId>,
}

impl Plan {
    pub(crate) fn all(&self) -> Copied {
        let mut all = self.with.clone();
        for node in &self.brought {
            all.add(&node.parts);
        }
        all
    }

    pub(crate) fn templates(&self) -> impl Iterator<Item = &Rc<Node>> {
        self.brought.iter().chain(&self.again)
    }

    pub(crate) fn sources(&self) -> HashSet<&PageId> {
        let brought = self.templates().flat_map(|node| &node.pages);
        self.pages.iter().chain(brought).collect()
    }

    pub(crate) fn meant(&self, page: &PageId, near: bool) -> PageId {
        let own = self.means.get(page).filter(|_| !near);
        own.unwrap_or(page).clone()
    }

    pub(crate) fn brings(&self, used: &PageId, near: bool) -> Vec<PageId> {
        let mut found = Vec::new();
        let mut next = vec![self.meant(used, near)];
        while let Some(page) = next.pop() {
            let brought = self.templates().find(|node| node.root == page);
            if let Some(node) = brought.filter(|_| !found.contains(&page)) {
                next.extend(node.uses.iter().map(|page| self.meant(page, node.near)));
                found.push(page);
            }
        }
        found
    }
}

#[derive(Default)]
struct Taken {
    moved: HashSet<PageId>,
    stay: HashSet<PageId>,
    copied: HashSet<String>,
    originals: HashMap<String, String>,
}

impl Taken {
    fn holds(&self, id: &str, near: bool) -> bool {
        let own = self.originals.get(id).filter(|_| !near);
        let own = own.is_some_and(|own| {
            self.copied.contains(own) || self.stay.contains(&PageId::stored(own))
        });
        own || self.copied.contains(id)
    }

    fn reached(mut self, plan: &Plan, found: Vec<Rc<Node>>) -> Vec<Rc<Node>> {
        let mut roots = HashSet::new();
        loop {
            let before = roots.len();
            for node in &found {
                let near = node.near;
                let makes = |page: &PageId| {
                    let meant = plan.meant(page, near);
                    self.moved.contains(&meant)
                        || roots.contains(&meant)
                        || meant != *page && self.stay.contains(&meant)
                };
                if !roots.contains(&node.root)
                    && (node.refers.iter().any(|id| self.holds(id, near))
                        || node.uses.iter().any(makes))
                {
                    roots.insert(node.root.clone());
                    self.copied.extend(node.things.iter().cloned());
                }
            }
            if roots.len() == before {
                break;
            }
        }
        let reached = found.into_iter().filter(|node| roots.contains(&node.root));
        reached.collect()
    }
}

fn outermost(nodes: Vec<Rc<Node>>) -> Vec<Rc<Node>> {
    let inside = |node: &Node| {
        let mut others = nodes.iter().filter(|other| other.root != node.root);
        others.any(|other| other.things.contains(node.root.as_str()))
    };
    let kept = nodes.iter().filter(|node| !inside(node));
    kept.cloned().collect()
}

impl<S: Store> Workspace<S> {
    pub(crate) fn encloses(
        &mut self,
        template: &PageId,
        owner: Option<&PageId>,
    ) -> Result<bool, Error> {
        Ok(self.around(owner)?.contains(template))
    }

    fn around(&mut self, owner: Option<&PageId>) -> Result<Vec<PageId>, Error> {
        let mut at = owner.cloned();
        let mut around = Vec::new();
        while let Some(owner) = at.filter(|owner| !around.contains(owner)) {
            let area = self.area_of(&owner)?;
            let doc = self.doc(&Document::Area(area))?;
            let parent = model::page(doc, owner.as_str()).and_then(|entry| entry.parent);
            at = self.template_above(parent.as_ref())?;
            around.push(owner);
        }
        Ok(around)
    }

    pub(crate) fn page_templates(
        &mut self,
        setup: &AutomationSetup,
    ) -> Result<Vec<(PageId, PageId)>, Error> {
        let mut found = Vec::new();
        for template in setup.templates() {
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

    pub(crate) fn plan(
        &mut self,
        root: &PageId,
        with: &Copied,
        becomes: &Becomes,
        nodes: &mut Nodes,
    ) -> Result<Plan, Error> {
        let area = self.area_of(root)?;
        let mut plan = Plan {
            pages: match with.pages {
                true => self.branch(&area, root)?,
                false => vec![root.clone()],
            },
            with: with.clone(),
            brought: Vec::new(),
            again: None,
            moves_root: matches!(becomes, Becomes::Template(_) | Becomes::Same(_)),
            apart: Vec::new(),
            means: HashMap::new(),
        };
        if *becomes == Becomes::Alone {
            return Ok(plan);
        }
        let own = self.template_of(root)?;
        let around = self.around(own.as_ref())?;
        if matches!(becomes, Becomes::Page(_)) {
            self.set_apart(&mut plan, own.as_ref(), nodes)?;
        }
        if let Some(own) = &own {
            self.find_means(&mut plan, own)?;
        }
        loop {
            let chosen = self.chosen(root, &plan.with)?;
            let taken = self.taken(&plan, &chosen, becomes)?;
            let mut next: VecDeque<PageId> =
                (plan.apart.iter()).map(|node| node.root.clone()).collect();
            for (automation, stays) in self.automations_copied(&chosen)? {
                if stays.is_none() {
                    let near = automation.template.is_some();
                    let used = self.page_templates(&automation.setup)?.into_iter();
                    next.extend(used.map(|(_, page)| plan.meant(&page, near)));
                }
            }
            let mut found = Vec::new();
            let mut seen = match becomes {
                Becomes::Page(_) => HashSet::new(),
                _ => plan.pages.iter().cloned().collect(),
            };
            while let Some(page) = next.pop_front() {
                if !seen.insert(page.clone()) {
                    continue;
                }
                let node = self.node(&page, own.as_ref(), nodes)?;
                next.extend(node.uses.iter().map(|page| plan.meant(page, node.near)));
                found.push(node);
            }
            let (again, brought) = (taken.reached(&plan, found).into_iter())
                .partition(|node| around.contains(&node.root));
            plan.again = outermost(again).pop();
            plan.brought = outermost(brought);
            if !self.take_missing(&mut plan, becomes)? {
                return Ok(plan);
            }
        }
    }

    fn set_apart(
        &mut self,
        plan: &mut Plan,
        own: Option<&PageId>,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        let mut apart: Vec<Rc<Node>> = Vec::new();
        let mut kept = Vec::new();
        for (at, page) in std::mem::take(&mut plan.pages).into_iter().enumerate() {
            if (apart.iter()).any(|node| node.things.contains(page.as_str())) {
                continue;
            }
            if at > 0 && self.template_of(&page)?.as_ref() == Some(&page) {
                let node = self.node(&page, own, nodes)?;
                plan.with.leave(&node.parts);
                apart.push(node);
            } else {
                kept.push(page);
            }
        }
        plan.pages = kept;
        plan.apart = apart;
        Ok(())
    }

    fn find_means(&mut self, plan: &mut Plan, own: &PageId) -> Result<(), Error> {
        let apart = plan.apart.iter().flat_map(|node| &node.pages);
        let inside: HashSet<PageId> = plan.pages.iter().chain(apart).cloned().collect();
        for (origin, copy) in self.origins(own)? {
            let copy = PageId::stored(&copy);
            if inside.contains(&copy) && self.template_of(&copy)?.as_ref() == Some(&copy) {
                plan.means.insert(PageId::stored(&origin), copy);
            }
        }
        Ok(())
    }

    fn taken(&mut self, plan: &Plan, chosen: &Chosen, becomes: &Becomes) -> Result<Taken, Error> {
        let things = self.things(&plan.pages, &plan.with)?;
        let mut taken = Taken::default();
        let mut tables = chosen.tables.clone();
        for node in &plan.apart {
            tables.extend(self.copied_tables(&node.parts)?);
        }
        let with_rows = tables.into_iter().filter(|(_, rows)| *rows);
        let with_rows: HashSet<BlockId> = with_rows.map(|(table, _)| table).collect();
        for (origin, copy) in chosen.origins() {
            let nested = || plan.apart.iter().any(|node| node.things.contains(copy));
            if !things.contains(copy) && !nested() {
                continue;
            }
            taken.originals.insert(origin.to_owned(), copy.to_owned());
            let (origin, copy) = (BlockId::stored(origin), BlockId::stored(copy));
            if with_rows.contains(&copy) {
                for page in self.written_row_pages(&copy)? {
                    if let Some((_, row)) = self.row_of(&page)? {
                        let original = id_of(&origin, &row).to_string();
                        taken.originals.insert(original, page.to_string());
                    }
                }
            }
        }
        taken.copied = things;
        match becomes {
            Becomes::Template(_) => taken.moved = plan.pages.iter().cloned().collect(),
            Becomes::Same(_) => {
                for page in &plan.pages {
                    taken.copied.remove(page.as_str());
                    taken.stay.insert(page.clone());
                }
            }
            Becomes::Page(_) | Becomes::Alone => {}
        }
        Ok(taken)
    }

    fn things(&mut self, pages: &[PageId], with: &Copied) -> Result<HashSet<String>, Error> {
        let mut pages = pages.to_vec();
        let mut things = HashSet::new();
        for (table, rows) in self.copied_tables(with)? {
            if rows {
                pages.extend(self.written_row_pages(&table)?);
            }
            things.insert(table.to_string());
        }
        things.extend(with.apps.iter().map(|app| app.part.to_string()));
        for page in pages {
            for view in self.views(&page, 0, usize::MAX)? {
                if !matches!(view.kind, BlockKind::Database | BlockKind::App) {
                    things.insert(view.block.to_string());
                }
            }
            things.insert(page.to_string());
        }
        Ok(things)
    }

    fn node(
        &mut self,
        template: &PageId,
        own: Option<&PageId>,
        nodes: &mut Nodes,
    ) -> Result<Rc<Node>, Error> {
        if let Some(known) = nodes.0.get(template) {
            return Ok(known.clone());
        }
        let near = match own {
            Some(own) => {
                self.encloses(own, Some(template))? || self.encloses(template, Some(own))?
            }
            None => false,
        };
        let parts = self.brought(template)?;
        let read = self.read_definition(
            template,
            &parts,
            Threads::LeftOut,
            template.clone(),
            &Becomes::Alone,
        )?;
        let area = self.area_of(template)?;
        let pages = self.branch(&area, template)?;
        let things = self.things(&pages, &parts)?;
        let mut refers = read.outside;
        let mut uses = Vec::new();
        for automation in self.automations()? {
            let by = automation.template.as_ref();
            if !by.is_some_and(|by| things.contains(by.as_str())) {
                continue;
            }
            refers.extend(automation.setup.parents().map(PageId::to_string));
            let used = self.page_templates(&automation.setup)?.into_iter();
            uses.extend(used.map(|(_, page)| page));
        }
        refers.retain(|id| !things.contains(id));
        uses.retain(|page| !things.contains(page.as_str()));
        let mut leans = Vec::new();
        for id in &refers {
            if let Some(template) = self.part_template(&BlockId::stored(id))? {
                leans.push((id.clone(), template));
            }
        }
        let node = Rc::new(Node {
            root: template.clone(),
            near,
            pages,
            parts,
            refers,
            leans,
            uses,
            things,
        });
        nodes.0.insert(template.clone(), node.clone());
        Ok(node)
    }

    fn take_missing(&mut self, plan: &mut Plan, becomes: &Becomes) -> Result<bool, Error> {
        let all = plan.all();
        let mut copied: HashSet<String> = all.apps.iter().map(|app| app.part.to_string()).collect();
        let tables = self.copied_tables(&all)?.into_iter();
        copied.extend(tables.map(|(table, _)| table.to_string()));
        for node in plan.brought.clone() {
            let mut missing = false;
            for (part, template) in &node.leans {
                missing |= !copied.contains(part) && !self.encloses(template, becomes.within())?;
            }
            if missing {
                let mut with = all.clone();
                with.pages = true;
                let mut more =
                    self.with_template_parts(&node.root, &with, true, becomes.within())?;
                more.leave(&with);
                more.pages = false;
                if more != Copied::default() {
                    plan.with.add(&more);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
