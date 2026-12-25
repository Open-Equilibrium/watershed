use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use crate::database::{self, Index};
use crate::joined::{self, Member};
use crate::liquid_template::Shipped;
use crate::order::Order;
use crate::role::Scope;
use crate::store::Store;
use crate::template::{Copied, CopiedPart, Definition, PagePart};
use crate::template_brought::{Becomes, Nodes, Plan};
use crate::told_name::quoted;
use crate::workspace::Workspace;
use crate::{
    BlockId, BlockKind, Cell, ChartValue, Database, Document, Error, FieldId, FieldKind, Layout,
    Missing, PageId, Permission, SelectOption, Stays, chart, link_index, model, values,
};

const CARDS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplatePreview {
    pub title: String,
    pub about: String,
    pub pages: Vec<String>,
    pub templates: Vec<String>,
    pub tables: Vec<PreviewTable>,
    pub shared: Vec<String>,
    pub views: Vec<PreviewView>,
    pub automations: Vec<(String, Vec<Missing>)>,
    pub board: Vec<(SelectOption, Vec<String>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateAutomation {
    pub name: String,
    pub stays: Option<Stays>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateAlong {
    pub automations: Vec<TemplateAutomation>,
    pub templates: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewTable {
    pub name: String,
    pub fields: usize,
    pub links: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewView {
    pub name: String,
    pub layout: Option<Layout>,
    pub by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateChoices {
    pub pages: Vec<String>,
    pub parts: Vec<TemplateChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateChoice {
    pub part: BlockId,
    pub name: String,
    pub icon: String,
    pub app: bool,
    pub rows: usize,
    pub own: bool,
    pub always: bool,
    pub elsewhere: usize,
    pub under: Option<BlockId>,
}

impl<S: Store> Workspace<S> {
    pub fn template_preview(&mut self, template: &PageId) -> Result<TemplatePreview, Error> {
        let origin = self.template_origin(template)?;
        self.preview_of(origin)
    }

    pub(crate) fn preview_of(&mut self, origin: Shipped) -> Result<TemplatePreview, Error> {
        let about = match &origin {
            Shipped::File(file) => file.about.clone(),
            Shipped::Page(_) => String::new(),
        };
        let copying = self.copying(origin, None, false)?;
        let parts = self.template_definition(copying, PageId::new()?)?;
        let own = own_pages(&parts.pages);
        let titles = |pages: Vec<&PagePart>| -> Vec<String> {
            pages.iter().map(|page| page.title.clone()).collect()
        };
        let mut preview = TemplatePreview {
            title: parts.pages[0].title.clone(),
            about,
            pages: titles(own[1..].to_vec()),
            templates: titles(parts.pages.iter().filter(|page| page.template).collect()),
            tables: Vec::new(),
            shared: Vec::new(),
            views: Vec::new(),
            automations: parts
                .automations
                .iter()
                .map(|part| (part.setup.name.clone(), part.setup.missing()))
                .collect(),
            board: Vec::new(),
        };
        for part in parts.tables.iter().filter(|part| part.template.is_none()) {
            let known = database::read(&part.doc, &part.id)?.ok_or(Error::NotFound)?;
            let mut links = Vec::new();
            for link in known.fields.iter().filter_map(|field| field.link.as_ref()) {
                links.extend(self.table_name_in(&parts, link)?);
            }
            preview.tables.push(PreviewTable {
                name: part.name.clone(),
                fields: known.fields.len(),
                links,
            });
        }
        for page in own {
            for view in Order::read(&page.doc).window(0, usize::MAX) {
                match view.kind {
                    BlockKind::Database => self.preview_tabs(&parts, &view, &mut preview)?,
                    BlockKind::Chart => {
                        let setup = chart::stored(&page.doc, &view.block).unwrap_or_default();
                        let table = match &setup.source {
                            Some(crate::ChartSource::Table(table)) => {
                                self.database_in(&parts, table)?
                            }
                            _ => None,
                        };
                        let value = match &setup.value {
                            ChartValue::Sum(field) | ChartValue::Average(field) => Some(field),
                            ChartValue::Count => setup.group.as_ref(),
                        };
                        preview.views.push(PreviewView {
                            name: view.title,
                            layout: None,
                            by: value.and_then(|field| named(table.as_ref()?, field)),
                        });
                    }
                    _ => {}
                }
            }
        }
        Ok(preview)
    }

    pub(crate) fn template_summary(
        &mut self,
        reader: &Permission,
        template: &PageId,
    ) -> Result<String, Error> {
        let [tables, templates, automations] = match self.template_origin(template)? {
            Shipped::File(file) => {
                let (tables, automations) = file.names();
                [tables, Vec::new(), automations]
            }
            Shipped::Page(page) => self.template_names(reader, &page)?,
        };
        let listed = [
            ("Tables", tables),
            ("Templates", templates),
            ("Automations, switched off", automations),
        ];
        let listed = listed.into_iter().filter(|(_, names)| !names.is_empty());
        Ok(listed
            .map(|(kind, names)| {
                let names: Vec<_> = names.iter().map(|name| quoted(name)).collect();
                format!("; {kind}: {}", names.join(", "))
            })
            .collect())
    }

    fn template_names(
        &mut self,
        reader: &Permission,
        template: &PageId,
    ) -> Result<[Vec<String>; 3], Error> {
        self.area_of(template)?;
        if !self.opens(reader, Scope::Page(template.clone()))? {
            return Err(Error::NotFound);
        }
        let with = self.brought(template)?;
        let becomes = Becomes::Page(None);
        let plan = self.plan(template, &with, &becomes, &mut Nodes::default())?;
        let chosen = self.chosen(template, &plan.with)?;
        let mut tables = Vec::new();
        for (table, _) in &chosen.tables {
            if self.shows_table(reader, table)? {
                tables.extend(self.table_name(table)?);
            }
        }
        let mut automations = Vec::new();
        let again = plan.again.iter();
        let again = again.map(|node| (node.root.clone(), node.parts.clone()));
        for (root, with) in std::iter::once((template.clone(), plan.all())).chain(again) {
            let chosen = self.chosen(&root, &with)?;
            for (automation, stays) in self.automations_copied(&chosen)? {
                let mut shown = stays.is_none();
                for table in automation.setup.tables() {
                    shown = shown && self.shows_table(reader, table)?;
                }
                automations.extend(shown.then_some(automation.setup.name));
            }
        }
        Ok([tables, self.titles_along(reader, &plan)?, automations])
    }

    fn titles_along(&mut self, reader: &Permission, plan: &Plan) -> Result<Vec<String>, Error> {
        let mut titles = Vec::new();
        for node in plan.templates() {
            let area = self.area_of(&node.root)?;
            for page in &node.pages {
                let known = model::page(self.doc(&Document::Area(area.clone()))?, page.as_str());
                let Some(known) = known.filter(|known| known.template) else {
                    continue;
                };
                if self.opens(reader, Scope::Page(page.clone()))? {
                    titles.push(known.title);
                }
            }
        }
        Ok(titles)
    }

    fn preview_tabs(
        &mut self,
        parts: &Definition,
        view: &crate::View,
        preview: &mut TemplatePreview,
    ) -> Result<(), Error> {
        let mut members = Vec::new();
        for table in view.tables() {
            let Some(database) = self.database_in(parts, table)? else {
                continue;
            };
            let name = self.table_name_in(parts, table)?.unwrap_or_default();
            if parts.tables.iter().all(|part| part.id != *table) && !preview.shared.contains(&name)
            {
                preview.shared.push(name.clone());
            }
            members.push(Member {
                id: table.clone(),
                name,
                database: Arc::new(database),
                hidden: Vec::new(),
            });
        }
        let known = match (&view.joined, members.first()) {
            (_, None) => return Ok(()),
            (None, Some(member)) => (*member.database).clone(),
            (Some(joined), _) => {
                let columns = joined::resolve(joined, &members, false).columns;
                Database {
                    name: view.title.clone(),
                    fields: columns.into_iter().map(|column| column.field).collect(),
                    page_template: None,
                }
            }
        };
        let own = (parts.tables.iter())
            .find(|part| part.id == view.block)
            .filter(|_| view.joined.is_none());
        for tab in &view.tabs {
            let by = match tab.setup.layout {
                Layout::Calendar => tab.setup.date.as_ref(),
                Layout::Board | Layout::Table => tab.setup.group.as_ref(),
            };
            preview.views.push(PreviewView {
                name: tab.setup.name.clone(),
                layout: Some(tab.setup.layout),
                by: by.and_then(|field| named(&known, field)),
            });
            let options = by
                .filter(|_| tab.setup.layout == Layout::Board && preview.board.is_empty())
                .and_then(|by| known.fields.iter().find(|field| field.id == *by))
                .filter(|field| field.kind == FieldKind::Select);
            if let (Some(field), Some(own)) = (options, own) {
                preview.board = board(&Index::read(&own.doc, &own.id)?, &known, field);
            }
        }
        Ok(())
    }

    fn database_in(
        &mut self,
        parts: &Definition,
        table: &BlockId,
    ) -> Result<Option<Database>, Error> {
        match parts.tables.iter().find(|part| part.id == *table) {
            Some(part) => database::read(&part.doc, table),
            None => self.database(table),
        }
    }

    fn table_name_in(
        &mut self,
        parts: &Definition,
        table: &BlockId,
    ) -> Result<Option<String>, Error> {
        match parts.tables.iter().find(|part| part.id == *table) {
            Some(part) => Ok(Some(part.name.clone())),
            None => self.table_name(table),
        }
    }

    pub fn template_choices(&mut self, page: &PageId) -> Result<TemplateChoices, Error> {
        let area = self.area_of(page)?;
        let template = self.template_of(page)?;
        let change = template.as_ref() == Some(page);
        let pages = self.branch(&area, page)?;
        let doc = self.doc(&Document::Area(area))?;
        let mut inside: HashSet<&PageId> = HashSet::new();
        let mut titles = Vec::new();
        for page in &pages[1..] {
            let Some(entry) = model::page(doc, page.as_str()) else {
                continue;
            };
            if entry.template || entry.parent.is_some_and(|parent| inside.contains(&parent)) {
                inside.insert(page);
            } else {
                titles.push(entry.title);
            }
        }
        let mut shown: Vec<(BlockId, String, bool)> = Vec::new();
        for page in &pages {
            for view in self.views(page, 0, usize::MAX)? {
                let app = view.kind == BlockKind::App;
                let parts = match app {
                    true => std::slice::from_ref(&view.block),
                    false => view.tables(),
                };
                for part in parts {
                    if !shown.iter().any(|(known, ..)| known == part) {
                        shown.push((part.clone(), view.title.clone(), app));
                    }
                }
            }
        }
        let mut always = Copied {
            pages: true,
            ..Copied::default()
        };
        if template.is_some() && !change {
            always = self.with_template_parts(page, &always, false, None)?;
        }
        let ids = |parts: Vec<CopiedPart>| parts.into_iter().map(|part| part.part);
        let mut found = Found {
            shown: shown.iter().map(|(block, ..)| block.clone()).collect(),
            always: ids(always.apps).chain(ids(always.tables)).collect(),
            parts: Vec::new(),
            uses: Vec::new(),
        };
        for (block, title, app) in &shown {
            if *app {
                self.app_choice(block, title, None, &mut found)?;
            } else {
                self.table_choice(block, None, &mut found)?;
            }
        }
        for table in found.always.clone() {
            self.table_choice(&table, None, &mut found)?;
        }
        self.share_used(page, change, &mut found)?;
        found.parts.retain(|part| !(change && part.app && part.own));
        Ok(TemplateChoices {
            pages: titles,
            parts: found.parts,
        })
    }

    fn share_used(&mut self, page: &PageId, change: bool, found: &mut Found) -> Result<(), Error> {
        let (base, becomes) = match change {
            true => (self.brought(page)?, Becomes::Same(page.clone())),
            false => (Copied::default(), Becomes::Template(None)),
        };
        let mut nodes = Nodes::default();
        loop {
            let mut with = base.clone();
            with.pages = true;
            for choice in found.parts.iter().filter(|choice| choice.own) {
                let part = CopiedPart {
                    part: choice.part.clone(),
                    rows: true,
                };
                match choice.app {
                    true => with.apps.push(part),
                    false => with.tables.push(part),
                }
            }
            let plan = self.plan(page, &with, &becomes, &mut nodes)?;
            let tables = self.copied_tables(&plan.all())?.into_iter();
            let tables = tables.map(|(table, _)| table).collect();
            if !found.settle(&plan, &tables) {
                return Ok(());
            }
        }
    }

    fn app_choice(
        &mut self,
        app: &BlockId,
        title: &str,
        under: Option<&BlockId>,
        found: &mut Found,
    ) -> Result<(), Error> {
        if found.parts.iter().any(|part| part.part == *app) {
            return Ok(());
        }
        let shown = self.app_views(app)?.into_iter().map(|(_, page)| page);
        let shown = self.of_rows(shown.collect())?;
        let mut rows = 0;
        for (table, _) in self.owned_tables(app)? {
            rows += self.database_index(&table)?.1.rows.len();
        }
        found.uses.push(Uses {
            shown,
            linked: Vec::new(),
        });
        found.parts.push(TemplateChoice {
            part: app.clone(),
            name: title.to_owned(),
            icon: String::new(),
            app: true,
            rows,
            own: true,
            always: found.always.contains(app),
            elsewhere: 0,
            under: under.cloned(),
        });
        Ok(())
    }

    fn of_rows(&mut self, pages: Vec<PageId>) -> Result<Vec<(PageId, Option<BlockId>)>, Error> {
        let mut found = Vec::new();
        for page in pages {
            let table = self.row_of(&page)?.map(|(table, _)| table);
            found.push((page, table));
        }
        Ok(found)
    }

    fn table_choice(
        &mut self,
        table: &BlockId,
        under: Option<&BlockId>,
        found: &mut Found,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(entry) = model::entry(doc, model::TABLES, table.as_str()) else {
            return Ok(());
        };
        let always = found.always.contains(table);
        if entry.get(crate::app::OWNING_APP).is_some()
            || (entry.get(model::TEMPLATE).is_some() && !always)
            || found.parts.iter().any(|part| part.part == *table)
        {
            return Ok(());
        }
        let linked = link_index::linkers(doc, table);
        let mut shown = self.table_views(table)?;
        shown.extend(self.joined_views(table)?);
        let shown = self.of_rows(shown.into_iter().map(|(page, _)| page).collect())?;
        found.uses.push(Uses { shown, linked });
        found.parts.push(TemplateChoice {
            part: table.clone(),
            name: entry.get(model::NAME).unwrap_or_default().to_owned(),
            icon: entry.get(model::ICON).unwrap_or_default().to_owned(),
            app: false,
            rows: self.database_index(table)?.1.rows.len(),
            own: true,
            always,
            elsewhere: 0,
            under: under.cloned(),
        });
        for link in database::link_targets(self.table_doc(table)?, table)? {
            if !found.shown.contains(&link) {
                self.table_choice(&link, Some(table), found)?;
            }
        }
        for page in self.written_row_pages(table)? {
            let views = |w: &mut Self| w.views(&page, 0, usize::MAX);
            for view in self.visiting(Document::Page(page.clone()), views)? {
                for shown in view.tables() {
                    if !found.shown.contains(shown) {
                        self.table_choice(shown, Some(table), found)?;
                    }
                }
                if view.kind == BlockKind::App && !found.shown.contains(&view.block) {
                    self.app_choice(&view.block, &view.title, Some(table), found)?;
                }
            }
        }
        Ok(())
    }

    pub fn template_along(&mut self, page: &PageId, with: &Copied) -> Result<TemplateAlong, Error> {
        let mut all = Copied::default();
        let mut becomes = Becomes::Template(None);
        if self.template_of(page)?.as_ref() == Some(page) {
            all = self.brought(page)?;
            becomes = Becomes::Same(page.clone());
        }
        all.add(with);
        let plan = self.plan(page, &all, &becomes, &mut Nodes::default())?;
        let chosen = self.chosen(page, &plan.with)?;
        let new = self.copied_tables(with)?;
        let mut automations = Vec::new();
        for (automation, stays) in self.automations_copied(&chosen)? {
            let uses = |(table, _): &_| automation.setup.tables().any(|used| used == table);
            if stays.is_some() || new.iter().any(uses) {
                let name = automation.setup.name;
                automations.push(TemplateAutomation { name, stays });
            }
        }
        let templates = self.titles_along(&Permission::Owner, &plan)?;
        Ok(TemplateAlong {
            automations,
            templates,
        })
    }
}

struct Uses {
    shown: Vec<(PageId, Option<BlockId>)>,
    linked: Vec<BlockId>,
}

struct Found {
    shown: Vec<BlockId>,
    always: Vec<BlockId>,
    parts: Vec<TemplateChoice>,
    uses: Vec<Uses>,
}

impl Found {
    fn settle(&mut self, plan: &Plan, tables: &HashSet<BlockId>) -> bool {
        let pages = plan.sources();
        let mut changed = false;
        for (choice, uses) in self.parts.iter_mut().zip(&self.uses) {
            let along = |table: &BlockId| *table == choice.part || tables.contains(table);
            let shown = uses.shown.iter().filter(|(page, table)| {
                !pages.contains(page) && !table.as_ref().is_some_and(along)
            });
            choice.elsewhere = shown.collect::<BTreeSet<_>>().len();
            let linked = choice.under.is_none() || uses.linked.iter().all(|by| tables.contains(by));
            if choice.own && !choice.always && (choice.elsewhere > 0 || !linked) {
                choice.own = false;
                changed = true;
            }
        }
        changed
    }
}

fn own_pages(pages: &[PagePart]) -> Vec<&PagePart> {
    let mut inside: HashSet<&PageId> = HashSet::new();
    let mut own = Vec::new();
    for page in pages {
        let within = |parent: &PageId| inside.contains(parent);
        if page.template || page.parent.as_ref().is_some_and(within) {
            inside.insert(&page.id);
        } else {
            own.push(page);
        }
    }
    own
}

fn named(database: &Database, field: &FieldId) -> Option<String> {
    let known = database.fields.iter().find(|known| known.id == *field)?;
    Some(known.name.clone())
}

fn board(
    index: &Index,
    database: &Database,
    by: &crate::Field,
) -> Vec<(SelectOption, Vec<String>)> {
    let title = database
        .fields
        .iter()
        .find(|field| field.kind == FieldKind::Text);
    let mut columns: Vec<_> = by
        .options
        .iter()
        .map(|option| (option.clone(), Vec::new()))
        .collect();
    for row in &index.rows {
        let options = row
            .cells
            .get(by.id.as_str())
            .map_or_else(Vec::new, values::ids);
        let Some(Cell::Text(name)) = title.and_then(|title| row.cells.get(title.id.as_str()))
        else {
            continue;
        };
        for (_, cards) in (columns.iter_mut())
            .filter(|(known, cards)| options.contains(&known.id.as_str()) && cards.len() < CARDS)
        {
            cards.push(name.clone());
        }
    }
    columns
}
