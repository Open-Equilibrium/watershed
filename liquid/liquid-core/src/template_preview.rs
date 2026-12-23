use std::collections::BTreeSet;

use crate::database::{self, Index};
use crate::order::Order;
use crate::store::Store;
use crate::template::{Copied, CopiedPart, Definition};
use crate::workspace::Workspace;
use crate::{
    BlockId, BlockKind, Cell, ChartValue, Database, Document, Error, FieldId, FieldKind, Layout,
    Missing, PageId, SelectOption, Stays, chart, link_index, model,
};

const CARDS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplatePreview {
    pub title: String,
    pub about: String,
    pub pages: Vec<String>,
    pub tables: Vec<PreviewTable>,
    pub shared: Vec<String>,
    pub views: Vec<PreviewView>,
    pub automations: Vec<(String, Vec<Missing>)>,
    pub board: Vec<(SelectOption, Vec<String>)>,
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
        let mut preview = TemplatePreview {
            title: parts.pages[0].title.clone(),
            about,
            pages: parts.pages[1..]
                .iter()
                .map(|page| page.title.clone())
                .collect(),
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
        for page in &parts.pages {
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
        let Some(known) = self.database_in(parts, &view.block)? else {
            return Ok(());
        };
        let own = parts.tables.iter().find(|part| part.id == view.block);
        if own.is_none() {
            let name = self.table_name(&view.block)?.unwrap_or_default();
            if !preview.shared.contains(&name) {
                preview.shared.push(name);
            }
        }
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
        let titles = pages[1..]
            .iter()
            .filter_map(|page| Some(model::page(doc, page.as_str())?.title))
            .collect();
        let mut shown: Vec<(BlockId, String, bool)> = Vec::new();
        for page in &pages {
            for view in self.views(page, 0, usize::MAX)? {
                let app = view.kind == BlockKind::App;
                if (app || view.kind == BlockKind::Database)
                    && !shown.iter().any(|(known, ..)| *known == view.block)
                {
                    shown.push((view.block, view.title, app));
                }
            }
        }
        let mut always = Copied {
            pages: true,
            ..Copied::default()
        };
        if template.is_some() && !change {
            always = self.with_template_parts(page, &always)?;
        }
        let ids = |parts: Vec<CopiedPart>| parts.into_iter().map(|part| part.part);
        let mut found = Found {
            pages,
            shown: shown.iter().map(|(block, ..)| block.clone()).collect(),
            always: ids(always.apps).chain(ids(always.tables)).collect(),
            parts: Vec::new(),
        };
        for (block, title, app) in &shown {
            if *app {
                let choice = self.app_choice(block, title, &found)?;
                if !change || !choice.own {
                    found.parts.push(choice);
                }
            } else {
                self.table_choice(block, None, &mut found)?;
            }
        }
        for table in found.always.clone() {
            self.table_choice(&table, None, &mut found)?;
        }
        self.share_linked(&mut found)?;
        Ok(TemplateChoices {
            pages: titles,
            parts: found.parts,
        })
    }

    fn app_choice(
        &mut self,
        app: &BlockId,
        title: &str,
        found: &Found,
    ) -> Result<TemplateChoice, Error> {
        let shown = self.app_views(app)?.into_iter().map(|(_, page)| page);
        let elsewhere = found.elsewhere(shown);
        let mut rows = 0;
        for (table, _) in self.owned_tables(app)? {
            rows += self.database_index(&table)?.1.rows.len();
        }
        let always = found.always.contains(app);
        Ok(TemplateChoice {
            part: app.clone(),
            name: title.to_owned(),
            icon: String::new(),
            app: true,
            rows,
            own: always || elsewhere == 0,
            always,
            elsewhere,
            under: None,
        })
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
        let shown = self.table_views(table)?.into_iter().map(|(page, _)| page);
        let elsewhere = found.elsewhere(shown);
        found.parts.push(TemplateChoice {
            part: table.clone(),
            name: entry.get(model::NAME).unwrap_or_default().to_owned(),
            icon: entry.get(model::ICON).unwrap_or_default().to_owned(),
            app: false,
            rows: self.database_index(table)?.1.rows.len(),
            own: always || elsewhere == 0,
            always,
            elsewhere,
            under: under.cloned(),
        });
        for link in database::link_targets(self.table_doc(table)?, table)? {
            if !found.shown.contains(&link) {
                self.table_choice(&link, Some(table), found)?;
            }
        }
        Ok(())
    }

    fn share_linked(&mut self, found: &mut Found) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        while let Some(at) = found.parts.iter().position(|part| {
            let linked = part.own && !part.always && part.under.is_some();
            linked
                && !link_index::linkers(doc, &part.part)
                    .iter()
                    .all(|linker| found.parts.iter().any(|by| by.own && by.part == *linker))
        }) {
            found.parts[at].own = false;
        }
        Ok(())
    }

    pub fn template_automations(
        &mut self,
        page: &PageId,
        with: &Copied,
    ) -> Result<Vec<(String, Option<Stays>)>, Error> {
        let mut all = Copied::default();
        if self.template_of(page)?.as_ref() == Some(page) {
            all = self.brought(page)?;
        }
        all.add(with);
        let chosen = self.chosen(page, &all)?;
        let new = self.copied_tables(with)?;
        let mut listed = Vec::new();
        for (automation, stays) in self.automations_copied(&chosen)? {
            let uses = |(table, _): &_| automation.setup.tables().any(|used| used == table);
            if stays.is_some() || new.iter().any(uses) {
                listed.push((automation.setup.name, stays));
            }
        }
        Ok(listed)
    }
}

struct Found {
    pages: Vec<PageId>,
    shown: Vec<BlockId>,
    always: Vec<BlockId>,
    parts: Vec<TemplateChoice>,
}

impl Found {
    fn elsewhere(&self, shown: impl Iterator<Item = PageId>) -> usize {
        let elsewhere: BTreeSet<PageId> = shown.filter(|page| !self.pages.contains(page)).collect();
        elsewhere.len()
    }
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
        let Some(Cell::Select(option)) = row.cells.get(by.id.as_str()) else {
            continue;
        };
        let name = title.and_then(|title| row.cells.get(title.id.as_str()));
        if let (Some((_, cards)), Some(Cell::Text(name))) = (
            columns.iter_mut().find(|(known, _)| known.id == *option),
            name,
        ) && cards.len() < CARDS
        {
            cards.push(name.clone());
        }
    }
    columns
}
