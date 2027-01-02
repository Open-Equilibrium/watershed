use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

use crate::liquid_template::Shipped;
use crate::model;
use crate::row_page::id_of;
use crate::store::Store;
use crate::template::{Copied, CopiedPart};
use crate::template_read::{Chosen, Threads};
use crate::workspace::Workspace;
use crate::{AutomationSetup, BlockId, BlockKind, Document, Error, PageId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Becomes {
    Page(Option<PageId>),
    Template(Option<PageId>),
    Saved,
}

impl Becomes {
    pub(crate) fn within(&self) -> Option<&PageId> {
        match self {
            Self::Page(within) | Self::Template(within) => within.as_ref(),
            Self::Saved => None,
        }
    }
}

pub(crate) struct Node {
    pub(crate) root: PageId,
    pub(crate) near: bool,
    pub(crate) pages: Vec<PageId>,
    pub(crate) parts: Copied,
    refers: BTreeSet<String>,
    loose: BTreeSet<String>,
    uses: Vec<PageId>,
    things: HashSet<String>,
}

#[derive(Default)]
pub(crate) struct Nodes {
    known: HashMap<PageId, Rc<Node>>,
    pub(crate) rowless: bool,
}

pub(crate) struct Plan {
    pub(crate) pages: Vec<PageId>,
    pub(crate) with: Copied,
    pub(crate) brought: Vec<Rc<Node>>,
    pub(crate) again: Option<Rc<Node>>,
    pub(crate) moves_root: bool,
    pub(crate) single_view: bool,
    apart: Vec<Rc<Node>>,
    means: HashMap<PageId, PageId>,
    originals: BTreeMap<String, String>,
    leaks: Option<Copied>,
}

impl Plan {
    pub(crate) fn alone(pages: Vec<PageId>, with: Copied) -> Self {
        Self {
            pages,
            with,
            brought: Vec::new(),
            again: None,
            moves_root: false,
            single_view: false,
            apart: Vec::new(),
            means: HashMap::new(),
            originals: BTreeMap::new(),
            leaks: None,
        }
    }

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
}

#[derive(Default)]
struct Taken {
    moved: HashSet<PageId>,
    copied: HashSet<String>,
    originals: HashMap<String, String>,
    in_rows: HashMap<PageId, HashSet<String>>,
}

impl Taken {
    fn holds(&self, id: &str, near: bool) -> bool {
        let own = self.originals.get(id).filter(|_| !near);
        own.is_some_and(|own| self.copied.contains(own)) || self.copied.contains(id)
    }

    fn reached(mut self, plan: &Plan, found: Vec<Rc<Node>>) -> Vec<Rc<Node>> {
        let mut roots = HashSet::new();
        loop {
            let before = roots.len();
            for node in &found {
                let near = node.near;
                let makes = |page: &PageId| {
                    let meant = plan.meant(page, near);
                    self.moved.contains(&meant) || roots.contains(&meant)
                };
                if !roots.contains(&node.root)
                    && (node.refers.iter().any(|id| self.holds(id, near))
                        || node.uses.iter().any(makes))
                {
                    roots.insert(node.root.clone());
                    self.copied.extend(node.things.iter().cloned());
                    self.copied
                        .extend(self.in_rows.remove(&node.root).unwrap_or_default());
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

    pub(crate) fn near(
        &mut self,
        own: Option<&PageId>,
        other: Option<&PageId>,
    ) -> Result<bool, Error> {
        let (Some(own), Some(other)) = (own, other) else {
            return Ok(false);
        };
        Ok(self.encloses(own, Some(other))? || self.encloses(other, Some(own))?)
    }

    pub(crate) fn around(&mut self, owner: Option<&PageId>) -> Result<Vec<PageId>, Error> {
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
        let mut plan = Plan::alone(self.pages_copied(root, with)?, with.clone());
        plan.moves_root = !matches!(becomes, Becomes::Page(_));
        let rows = !nodes.rowless && *becomes != Becomes::Saved;
        let own = self.template_of(root)?;
        let around = self.around(own.as_ref())?;
        if matches!(becomes, Becomes::Page(_)) {
            self.set_apart(&mut plan, own.as_ref(), rows, nodes)?;
        }
        if let Some(own) = &own {
            self.find_means(&mut plan, own)?;
        }
        loop {
            let chosen = self.chosen(root, &plan.with)?;
            let mut next: VecDeque<PageId> =
                (plan.apart.iter()).map(|node| node.root.clone()).collect();
            for automation in self.automations_copied(&chosen)? {
                let near = self.near(own.as_ref(), automation.template.as_ref())?;
                let used = self.page_templates(&automation.setup)?.into_iter();
                next.extend(used.map(|(_, page)| plan.meant(&page, near)));
            }
            for (table, _) in &chosen.tables {
                if let Some(page) = self.named_template(table)? {
                    let by = self.table_template(table)?;
                    let near = self.near(own.as_ref(), by.as_ref())?;
                    next.push_back(plan.meant(&page, near));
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
                let node = self.node(&page, own.as_ref(), rows, nodes)?;
                next.extend(node.uses.iter().map(|page| plan.meant(page, node.near)));
                found.push(node);
            }
            if found.is_empty() {
                return Ok(plan);
            }
            let taken = self.taken(&plan, &chosen, &found)?;
            let (again, brought) = (taken.reached(&plan, found).into_iter())
                .partition(|node| around.contains(&node.root));
            plan.again = outermost(again).pop();
            plan.brought = outermost(brought);
            if !self.take_missing(&mut plan, becomes.within(), rows)? {
                return Ok(plan);
            }
        }
    }

    pub(crate) fn pages_copied(
        &mut self,
        root: &PageId,
        with: &Copied,
    ) -> Result<Vec<PageId>, Error> {
        if !with.pages {
            return Ok(vec![root.clone()]);
        }
        let area = self.area_of(root)?;
        self.branch(&area, root)
    }

    fn set_apart(
        &mut self,
        plan: &mut Plan,
        own: Option<&PageId>,
        rows: bool,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        let mut apart: Vec<Rc<Node>> = Vec::new();
        let mut kept = Vec::new();
        for (at, page) in std::mem::take(&mut plan.pages).into_iter().enumerate() {
            if (apart.iter()).any(|node| node.things.contains(page.as_str())) {
                continue;
            }
            if at > 0 && self.template_of(&page)?.as_ref() == Some(&page) {
                let node = self.node(&page, own, rows, nodes)?;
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
        plan.originals = self.origins(own)?;
        for (origin, copy) in &plan.originals {
            let copy = PageId::stored(copy);
            if self.any_page(&copy).is_some()
                && self.page_lives(&copy)?
                && self.template_of(&copy)?.as_ref() == Some(&copy)
                && self.encloses(own, Some(&copy))?
            {
                plan.means.insert(PageId::stored(origin), copy);
            }
        }
        Ok(())
    }

    fn taken(&mut self, plan: &Plan, chosen: &Chosen, found: &[Rc<Node>]) -> Result<Taken, Error> {
        let loose = found.iter().flat_map(|node| &node.loose).cloned().collect();
        let mut taken = Taken {
            copied: self.things(&plan.pages, &plan.with)?,
            ..Taken::default()
        };
        taken.copied.extend(self.in_rows(&plan.with, &loose)?);
        let mut within: HashMap<BlockId, Vec<&PageId>> = HashMap::new();
        for node in found {
            let in_rows = self.in_rows(&node.parts, &loose)?;
            taken.in_rows.insert(node.root.clone(), in_rows);
            if !loose.is_empty() {
                let tables = self.copied_tables(&node.parts)?.into_iter();
                for (table, _) in tables.filter(|(_, rows)| *rows) {
                    within.entry(table).or_default().push(&node.root);
                }
            }
        }
        for (origin, copy) in chosen.origins() {
            taken.originals.insert(origin.to_owned(), copy.to_owned());
            if loose.is_empty() {
                continue;
            }
            let (origin, copied) = (BlockId::stored(origin), BlockId::stored(copy));
            let now = chosen.tables.contains(&(copied.clone(), true));
            let later = within.get(&copied).cloned().unwrap_or_default();
            if !now && later.is_empty() {
                continue;
            }
            for row in self.table_index(&copied)?.1.row_ids() {
                let original = id_of(&origin, &row).to_string();
                if !loose.contains(&original) {
                    continue;
                }
                let copy = id_of(&copied, &row).to_string();
                if now {
                    taken.copied.insert(copy.clone());
                }
                for root in &later {
                    let rows = taken.in_rows.entry((*root).clone()).or_default();
                    rows.insert(copy.clone());
                }
                taken.originals.insert(original, copy);
            }
        }
        if plan.moves_root {
            taken.moved = plan.pages.iter().cloned().collect();
        }
        Ok(taken)
    }

    fn things(&mut self, pages: &[PageId], with: &Copied) -> Result<HashSet<String>, Error> {
        let mut things = HashSet::new();
        let tables = self.copied_tables(with)?.into_iter();
        things.extend(tables.map(|(table, _)| table.to_string()));
        things.extend(with.apps.iter().map(|app| app.part.to_string()));
        for page in pages {
            things.extend(self.blocks_on(page)?);
            things.insert(page.to_string());
        }
        Ok(things)
    }

    fn in_rows(
        &mut self,
        with: &Copied,
        loose: &BTreeSet<String>,
    ) -> Result<HashSet<String>, Error> {
        let mut found = HashSet::new();
        if loose.is_empty() {
            return Ok(found);
        }
        for (table, rows) in self.copied_tables(with)? {
            if rows {
                for page in self.written_row_pages(&table)? {
                    found.extend(self.blocks_on(&page)?);
                }
                let rows = self.every_row_page(&table)?;
                found.extend(rows.iter().map(PageId::to_string));
            }
        }
        found.retain(|id| loose.contains(id));
        Ok(found)
    }

    fn blocks_on(&mut self, page: &PageId) -> Result<Vec<String>, Error> {
        let views = self.views(page, 0, usize::MAX)?.into_iter();
        let own = views.filter(|view| !matches!(view.kind, BlockKind::Database | BlockKind::App));
        Ok(own.map(|view| view.block.to_string()).collect())
    }

    fn node(
        &mut self,
        template: &PageId,
        own: Option<&PageId>,
        rows: bool,
        nodes: &mut Nodes,
    ) -> Result<Rc<Node>, Error> {
        if let Some(known) = nodes.known.get(template) {
            return Ok(known.clone());
        }
        let near = self.near(own, Some(template))?;
        let mut parts = self.brought(template)?;
        if !rows {
            parts.leave_rows();
        }
        let pages = self.pages_copied(template, &parts)?;
        let things = self.things(&pages, &parts)?;
        let mut refers = self.outside(&pages, &parts, Threads::LeftOut)?;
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
        for (table, _) in self.copied_tables(&parts)? {
            uses.extend(self.named_template(&table)?);
        }
        refers.retain(|id| !things.contains(id));
        uses.retain(|page| !things.contains(page.as_str()));
        let mut loose = BTreeSet::new();
        for id in &refers {
            let table = self.table_name(&BlockId::stored(id))?;
            let part = table.is_some() || self.is_app(id)?;
            if !part && self.any_page(&PageId::stored(id)).is_none() {
                loose.insert(id.clone());
            }
        }
        for id in self.in_rows(&parts, &loose)? {
            refers.remove(&id);
            loose.remove(&id);
        }
        let node = Rc::new(Node {
            root: template.clone(),
            near,
            pages,
            parts,
            refers,
            loose,
            uses,
            things,
        });
        nodes.known.insert(template.clone(), node.clone());
        Ok(node)
    }

    fn take_missing(
        &mut self,
        plan: &mut Plan,
        within: Option<&PageId>,
        rows: bool,
    ) -> Result<bool, Error> {
        let all = plan.all();
        let mut copied: HashSet<String> = all.apps.iter().map(|app| app.part.to_string()).collect();
        let tables = self.copied_tables(&all)?.into_iter();
        copied.extend(tables.map(|(table, _)| table.to_string()));
        for node in plan.brought.clone() {
            let mut missing = Copied::default();
            for id in &node.refers {
                let own = plan.originals.get(id).filter(|_| !node.near);
                let part = BlockId::stored(own.unwrap_or(id));
                let Some(template) = self.part_template(&part)? else {
                    continue;
                };
                if copied.contains(part.as_str()) || self.encloses(&template, within)? {
                    continue;
                }
                let app = self.is_app(part.as_str())?;
                let part = CopiedPart { part, rows };
                match app {
                    true => missing.apps.push(part),
                    false => missing.tables.push(part),
                }
            }
            if missing != Copied::default() {
                let leaks = match plan.leaks.take() {
                    Some(leaks) => leaks,
                    None => {
                        let mut leaks = self.with_parts(&plan.pages, &plan.with, rows, within)?;
                        leaks.leave(&plan.with);
                        leaks
                    }
                };
                missing.add(&plan.with);
                let mut more = self.with_parts(&plan.pages, &missing, rows, within)?;
                more.leave(&all);
                more.leave(&leaks);
                more.pages = false;
                plan.leaks = Some(leaks);
                if more != Copied::default() {
                    plan.with.add(&more);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
