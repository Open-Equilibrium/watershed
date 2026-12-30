use std::collections::HashSet;

use crate::database;
use crate::liquid_template::Shipped;
use crate::order::Order;
use crate::role::Scope;
use crate::store::Store;
use crate::template::{Definition, PagePart};
use crate::template_automation::Copying;
use crate::template_brought::{Becomes, Nodes, Plan};
use crate::told_name::quoted;
use crate::workspace::Workspace;
use crate::{BlockId, BlockKind, Document, Error, PageId, Permission, model};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplatePreview {
    pub title: String,
    pub about: String,
    pub pages: Vec<String>,
    pub templates: Vec<String>,
    pub tables: Vec<PreviewTable>,
    pub apps: Vec<String>,
    pub shared: Vec<String>,
    pub automations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewTable {
    pub name: String,
    pub fields: usize,
    pub links: Vec<String>,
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
        let parts = match copying {
            Copying::Page(page, with, becomes) => self.read_sketch(&page, with, &becomes)?,
            file => self.template_definition(file, PageId::new()?)?,
        };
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
            apps: Vec::new(),
            shared: Vec::new(),
            automations: parts
                .automations
                .iter()
                .map(|part| part.setup.name.clone())
                .collect(),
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
                if view.kind == BlockKind::App {
                    let own = parts.apps.iter().any(|app| app.id == view.block);
                    let names = if own {
                        &mut preview.apps
                    } else {
                        &mut preview.shared
                    };
                    names.push(view.title);
                }
            }
        }
        let mut used = Vec::new();
        for id in &parts.outside {
            used.extend(self.table_name(&BlockId::stored(id))?);
        }
        used.sort_unstable();
        used.dedup();
        preview.shared.extend(used);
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
            for automation in self.automations_copied(&chosen)? {
                let mut shown = true;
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
