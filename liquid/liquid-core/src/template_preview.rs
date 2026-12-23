use std::collections::BTreeSet;
use std::sync::Arc;

use crate::database::{self, Index};
use crate::joined::{self, Member};
use crate::order::Order;
use crate::store::Store;
use crate::template::{Copied, CopiedPart, Definition, PagePart};
use crate::workspace::Workspace;
use crate::{
    BlockId, BlockKind, Cell, ChartValue, Database, Document, Error, FieldId, FieldKind, Layout,
    Missing, PageId, SelectOption, Stays, chart, link_index, model, values,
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
    pub brings: Vec<String>,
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
        let about = self.template_about(template)?;
        let parts = self.template_definition(template, PageId::new()?)?;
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
        for part in &parts.tables {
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

    pub(crate) fn template_summary(&mut self, template: &PageId) -> Result<String, Error> {
        let preview = self.template_preview(template)?;
        let tables = preview.tables.into_iter().map(|table| table.name);
        let automations = preview.automations.into_iter().map(|(name, _)| name);
        Ok([
            ("Tables", tables.collect::<Vec<_>>()),
            ("Templates", preview.templates),
            ("Automations, switched off", automations.collect()),
        ]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(kind, names)| format!("; {kind}: {}", names.join(", ")))
        .collect())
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
        let mut inside: Vec<&PageId> = Vec::new();
        let mut titles = Vec::new();
        for page in &pages[1..] {
            let Some(entry) = model::page(doc, page.as_str()) else {
                continue;
            };
            if entry.template || entry.parent.is_some_and(|parent| inside.contains(&&parent)) {
                inside.push(page);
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
            always = self.with_template_parts(page, &always, false)?;
        }
        let ids = |parts: Vec<CopiedPart>| parts.into_iter().map(|part| part.part);
        let mut found = Found {
            pages,
            shown: shown.iter().map(|(block, ..)| block.clone()).collect(),
            always: ids(always.apps).chain(ids(always.tables)).collect(),
            parts: Vec::new(),
            uses: Vec::new(),
            along: Vec::new(),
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
        found.along = self.templates_along(&found.parts)?;
        found.share_used();
        found.parts.retain(|part| !(change && part.app && part.own));
        Ok(TemplateChoices {
            pages: titles,
            parts: found.parts,
        })
    }

    fn templates_along(&mut self, parts: &[TemplateChoice]) -> Result<Vec<Along>, Error> {
        let mut along = Vec::new();
        for automation in self.automations()? {
            let tables: Vec<BlockId> = automation.setup.tables().cloned().collect();
            let offered = |table: &BlockId| parts.iter().any(|part| part.part == *table);
            if !tables.iter().all(offered) {
                continue;
            }
            for (_, page) in self.page_templates(&automation.setup)? {
                let area = self.area_of(&page)?;
                let pages = self.branch(&area, &page)?;
                along.push(Along {
                    tables: tables.clone(),
                    pages,
                });
            }
        }
        Ok(along)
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

    pub fn template_automations(
        &mut self,
        page: &PageId,
        with: &Copied,
    ) -> Result<Vec<TemplateAutomation>, Error> {
        let mut all = Copied::default();
        if self.template_of(page)?.as_ref() == Some(page) {
            all = self.brought(page)?;
        }
        all.add(with);
        let chosen = self.chosen(page, &all)?;
        let new = self.copied_tables(with)?;
        let pages = match all.pages {
            true => {
                let area = self.area_of(page)?;
                self.branch(&area, page)?
            }
            false => vec![page.clone()],
        };
        let brought = self.brought_templates(&pages, &all)?;
        let titles = self.page_titles()?;
        let mut listed = Vec::new();
        for (automation, stays) in self.automations_copied(&chosen)? {
            let uses = |(table, _): &_| automation.setup.tables().any(|used| used == table);
            if stays.is_some() || new.iter().any(uses) {
                let mut brings = Vec::new();
                for (_, page) in self.page_templates(&automation.setup)? {
                    if stays.is_none() && brought.under(&page).is_some() {
                        brings.extend(titles.get(&page).cloned());
                    }
                }
                listed.push(TemplateAutomation {
                    name: automation.setup.name,
                    stays,
                    brings,
                });
            }
        }
        Ok(listed)
    }
}

struct Uses {
    shown: Vec<(PageId, Option<BlockId>)>,
    linked: Vec<BlockId>,
}

struct Found {
    pages: Vec<PageId>,
    shown: Vec<BlockId>,
    always: Vec<BlockId>,
    parts: Vec<TemplateChoice>,
    uses: Vec<Uses>,
    along: Vec<Along>,
}

struct Along {
    tables: Vec<BlockId>,
    pages: Vec<PageId>,
}

impl Found {
    fn owns(&self, table: &BlockId) -> bool {
        self.parts.iter().any(|by| by.own && by.part == *table)
    }

    fn elsewhere(&self, at: usize) -> usize {
        let part = &self.parts[at].part;
        let along = |table: &BlockId| table == part || self.owns(table);
        let brought = |page: &PageId| {
            let mut beside = self.along.iter();
            beside.any(|by| by.pages.contains(page) && by.tables.iter().all(along))
        };
        let shown = self.uses[at].shown.iter().filter(|(page, table)| {
            !self.pages.contains(page) && !brought(page) && !table.as_ref().is_some_and(along)
        });
        shown.collect::<BTreeSet<_>>().len()
    }

    fn comes_along(&self, at: usize) -> bool {
        let part = &self.parts[at];
        let linked = || self.uses[at].linked.iter().all(|by| self.owns(by));
        part.always || self.elsewhere(at) == 0 && (part.under.is_none() || linked())
    }

    fn share_used(&mut self) {
        while let Some(at) =
            (0..self.parts.len()).find(|at| self.parts[*at].own && !self.comes_along(*at))
        {
            self.parts[at].own = false;
        }
        for at in 0..self.parts.len() {
            self.parts[at].elsewhere = self.elsewhere(at);
        }
    }
}

fn own_pages(pages: &[PagePart]) -> Vec<&PagePart> {
    let mut inside: Vec<&PageId> = Vec::new();
    let mut own = Vec::new();
    for page in pages {
        let within = |parent: &PageId| inside.contains(&parent);
        if page.template || page.parent.as_ref().is_some_and(within) {
            inside.push(&page.id);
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
