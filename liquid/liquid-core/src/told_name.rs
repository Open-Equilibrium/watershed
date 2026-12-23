use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::capability::CapabilityRef;
use crate::revision::quoted;
use crate::role::Scope;
use crate::store::Store;
use crate::template_automation::Copying;
use crate::{
    AreaId, AutomationId, BlockId, Error, FieldId, Filter, PageId, Permission, RoleId, RowId,
    SourceId, Workspace,
};

const OPEN: char = '\u{2}';
const CLOSE: char = '\u{3}';

#[derive(Serialize, Deserialize)]
pub(crate) enum ToldName {
    Page(PageId),
    ThePage(PageId),
    Table(BlockId),
    TheSource(SourceId),
    Row(BlockId, RowId),
    Field(BlockId, FieldId),
    App(BlockId),
    Automation(AutomationId),
    Capability(CapabilityRef),
    Area(AreaId),
    Role(RoleId),
    Condition(BlockId, Vec<Filter>),
    MadeFrom(PageId),
}

impl ToldName {
    pub(crate) fn later(&self) -> String {
        let name = serde_json::to_string(self).unwrap_or_default();
        format!("{OPEN}{name}{CLOSE}")
    }
}

pub(crate) fn literal(text: &str) -> String {
    text.replace([OPEN, CLOSE], "")
}

impl<S: Store> Workspace<S> {
    pub(crate) fn told(
        &mut self,
        reader: &Permission,
        text: &str,
        titles: &HashMap<PageId, String>,
    ) -> String {
        let mut told = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(OPEN) {
            told.push_str(before);
            let (name, later) = after.split_once(CLOSE).unwrap_or((after, ""));
            if let Ok(name) = serde_json::from_str(name) {
                told.push_str(&self.name_for(reader, &name, titles));
            }
            rest = later;
        }
        told + rest
    }

    fn name_for(
        &mut self,
        reader: &Permission,
        name: &ToldName,
        titles: &HashMap<PageId, String>,
    ) -> String {
        let found = self.found_for(reader, name, titles).ok().flatten();
        found.unwrap_or_else(|| {
            match name {
                ToldName::Page(_) | ToldName::Capability(_) => return quoted(""),
                ToldName::ThePage(_) => "a Page",
                ToldName::Table(_) => "a deleted Table",
                ToldName::TheSource(_) => "a Source",
                ToldName::Row(..) => "a row",
                ToldName::Field(..) => "a deleted field",
                ToldName::App(_) => "an App",
                ToldName::Automation(_) => "an Automation",
                ToldName::Area(_) => "an Area",
                ToldName::Role(_) => "a Role",
                ToldName::Condition(..) => "only under a condition",
                ToldName::MadeFrom(_) => "",
            }
            .into()
        })
    }

    fn found_for(
        &mut self,
        reader: &Permission,
        name: &ToldName,
        titles: &HashMap<PageId, String>,
    ) -> Result<Option<String>, Error> {
        Ok(match name {
            ToldName::Page(page) => match titles.get(page) {
                Some(title) => self
                    .opens(reader, Scope::Page(page.clone()))?
                    .then(|| quoted(title)),
                None => match self.told_page_title(reader, page)? {
                    Some(title) => Some(quoted(&title)),
                    None => crate::liquid_template::title_of(page).map(|title| quoted(&title)),
                },
            },
            ToldName::ThePage(page) => self
                .opens(reader, Scope::Page(page.clone()))?
                .then(|| self.any_page(page))
                .flatten()
                .map(|(_, title)| format!("the Page {}", quoted(&title))),
            ToldName::Table(table) => self
                .shows_table(reader, table)?
                .then(|| self.any_table_name(table))
                .flatten()
                .map(|name| quoted(&name)),
            ToldName::TheSource(source) => self
                .opens(reader, Scope::Source(source.clone()))?
                .then(|| self.any_source_name(source))
                .flatten()
                .map(|name| format!("the Source {}", quoted(&name))),
            ToldName::Row(table, row) => self.told_row(reader, table, row)?,
            ToldName::Field(table, field) => {
                let shown = self.shows_table(reader, table)?;
                let database = self.database(table)?.filter(|_| shown);
                let field = database.as_ref().and_then(|found| found.field(field).ok());
                field.map(|field| field.name.clone())
            }
            ToldName::App(app) => {
                let shown = self.app_readable(reader, app)?;
                let known = self.apps()?.into_iter().find(|known| known.id == *app);
                known.filter(|_| shown).map(|known| known.name)
            }
            ToldName::Automation(automation) => {
                let setup = self.automation(automation)?.setup;
                for table in setup.tables() {
                    if !self.shows_table(reader, table)? {
                        return Ok(None);
                    }
                }
                Some(quoted(&setup.name))
            }
            ToldName::Capability(item) => {
                let area = self.capabilities_area()?.ok_or(Error::NotFound)?;
                let shown = self.opens(reader, Scope::Area(area))?;
                let label = self.capability_label(item)?.filter(|_| shown);
                label.map(|(_, name)| quoted(&name))
            }
            ToldName::Area(area) => {
                let shown = self.opens(reader, Scope::Area(area.clone()))?;
                let known = self.areas()?.into_iter().find(|known| known.id == *area);
                known.filter(|_| shown).map(|known| quoted(&known.name))
            }
            ToldName::Role(role) => match reader {
                Permission::Role(own) if own != role => None,
                Permission::Agent {
                    role: own,
                    grant_role,
                    ..
                } if own != role && grant_role != role => None,
                _ => Some(quoted(&self.role(role)?.setup.name)),
            },
            ToldName::Condition(table, conditions) => self
                .shows_table(reader, table)?
                .then(|| self.fields_of(table))
                .transpose()?
                .map(|fields| crate::step_condition::only_if_text(&fields, conditions)),
            ToldName::MadeFrom(template) => {
                if !matches!(reader, Permission::Owner)
                    && let copying @ Copying::Page(..) = self.copies_of(template)?
                {
                    self.check_copied(reader, copying)?;
                }
                Some(self.template_summary(template)?)
            }
        })
    }

    fn opens(&mut self, reader: &Permission, scope: Scope) -> Result<bool, Error> {
        Ok(self.permission_allows(reader, &scope)?.read)
    }
}
