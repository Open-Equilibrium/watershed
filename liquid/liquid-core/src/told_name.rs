use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::capability::CapabilityRef;
use crate::revision::Known;
use crate::role::Scope;
use crate::skipped_step::listed;
use crate::step_condition::SHORT;
use crate::store::Store;
use crate::{
    AreaId, AutomationId, BlockId, Error, FieldId, Filter, Mutation, PageId, Permission, RoleId,
    RowId, SourceId, Workspace,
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
    Automated(Box<Mutation>, Option<(String, String)>, bool),
}

impl ToldName {
    pub(crate) fn later(&self) -> String {
        let name = serde_json::to_string(self).unwrap_or_default();
        format!("{OPEN}{name}{CLOSE}")
    }
}

pub(crate) fn fields_later(table: &BlockId, fields: &[FieldId]) -> String {
    let name = |field: &FieldId| ToldName::Field(table.clone(), field.clone()).later();
    listed(fields.iter().map(name).collect())
}

pub fn quoted(name: &str) -> String {
    let shown = unposed(name);
    let shown = if shown.trim().is_empty() {
        "Untitled"
    } else {
        &shown
    };
    format!("“{shown}”")
}

pub(crate) fn quoted_value(value: &str) -> String {
    format!("“{}”", unposed(value))
}

fn unposed(text: &str) -> String {
    text.chars()
        .filter_map(|letter| match letter {
            '“' | '”' | '„' | '‟' => Some('"'),
            '\n' | '\r' | '\t' | '\u{2028}' | '\u{2029}' => Some(' '),
            letter if letter.is_control() || turns(letter) => None,
            letter => Some(letter),
        })
        .collect()
}

fn turns(letter: char) -> bool {
    matches!(
        letter,
        '\u{61c}'
            | '\u{200e}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
    )
}

impl ToldName {
    pub(crate) fn unnamed(&self) -> String {
        match self {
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
            ToldName::Automated(..) => ". It uses something deleted or hidden",
        }
        .into()
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn names_told(
        &mut self,
        reader: &Permission,
        text: &str,
        titles: &HashMap<PageId, String>,
        known: &mut Known,
    ) -> String {
        let mut told = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(OPEN) {
            told.push_str(before);
            let (name, later) = after.split_once(CLOSE).unwrap_or((after, ""));
            if let Ok(name) = serde_json::from_str(name) {
                told.push_str(&self.name_for(reader, &name, titles, known));
            }
            rest = later;
        }
        told + rest
    }

    pub(crate) fn name_for(
        &mut self,
        reader: &Permission,
        name: &ToldName,
        titles: &HashMap<PageId, String>,
        known: &mut Known,
    ) -> String {
        let now = self.name_now(reader, name, titles, known).ok().flatten();
        let found = match reader {
            Permission::Owner => now.or_else(|| self.last_name(name)),
            _ => now,
        };
        found.unwrap_or_else(|| name.unnamed())
    }

    fn last_name(&mut self, name: &ToldName) -> Option<String> {
        match name {
            ToldName::Page(page) => self.row_page_title(page).ok()?,
            ToldName::ThePage(page) => {
                let (_, title) = self.any_page(page)?;
                return Some(format!("the Page {}", quoted(&title)));
            }
            ToldName::Table(table) => self.any_table_name(table),
            ToldName::TheSource(source) => {
                let name = self.any_source_name(source)?;
                return Some(format!("the Source {}", quoted(&name)));
            }
            ToldName::Capability(item) => self.capability_label(item).ok()?.map(|(_, name)| name),
            ToldName::Row(..)
            | ToldName::Field(..)
            | ToldName::App(_)
            | ToldName::Automation(_)
            | ToldName::Area(_)
            | ToldName::Role(_)
            | ToldName::Condition(..)
            | ToldName::MadeFrom(_)
            | ToldName::Automated(..) => None,
        }
        .map(|name| quoted(&name))
    }

    fn name_now(
        &mut self,
        reader: &Permission,
        name: &ToldName,
        titles: &HashMap<PageId, String>,
        known: &mut Known,
    ) -> Result<Option<String>, Error> {
        Ok(match name {
            ToldName::Page(page) => {
                let title = match self.title_now(reader, page, titles)? {
                    None => crate::liquid_template::title_of(page),
                    title => title,
                };
                title.map(|title| quoted(&title))
            }
            ToldName::ThePage(page) => {
                let title = self.title_now(reader, page, titles)?;
                title.map(|title| format!("the Page {}", quoted(&title)))
            }
            ToldName::Table(table) => {
                let shown = self.shows_table(reader, table)?;
                let name = self.table_name(table)?.filter(|_| shown);
                name.map(|name| quoted(&name))
            }
            ToldName::TheSource(source) => {
                let shown = self.opens(reader, Scope::Source(source.clone()))?;
                shown
                    .then(|| self.source_name(source))
                    .transpose()?
                    .map(|name| format!("the Source {}", quoted(&name)))
            }
            ToldName::Row(table, row) => self.told_row(reader, table, row)?,
            ToldName::Field(table, field) => {
                let shown = self.shows_table(reader, table)?;
                let database = self.database(table)?.filter(|_| shown);
                let field = database.as_ref().and_then(|found| found.field(field).ok());
                field.map(|field| quoted(&field.name))
            }
            ToldName::App(app) => {
                let shown = self.app_readable(reader, app)?;
                let known = self.apps()?.into_iter().find(|known| known.id == *app);
                known.filter(|_| shown).map(|known| quoted(&known.name))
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
                let shown = shown && self.is_capability(item)?;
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
                .map(|fields| crate::step_condition::only_if_text(&fields, conditions, SHORT)),
            ToldName::Automated(mutation, before, starts) => {
                let before = before.as_ref().map(|(_, name)| name.as_str());
                self.automation_told(reader, mutation, before, *starts)?
            }
            ToldName::MadeFrom(template) => {
                if !known.made.contains_key(template) {
                    let made = self.template_summary(reader, template).unwrap_or_default();
                    known.made.insert(template.clone(), made);
                }
                known.made.get(template).cloned()
            }
        })
    }

    fn title_now(
        &mut self,
        reader: &Permission,
        page: &PageId,
        titles: &HashMap<PageId, String>,
    ) -> Result<Option<String>, Error> {
        let Some(title) = titles.get(page) else {
            return self.readable_row_title(page, reader);
        };
        let shown = self.opens(reader, Scope::Page(page.clone()))?;
        Ok(shown.then(|| title.clone()))
    }

    pub(crate) fn opens(&mut self, reader: &Permission, scope: Scope) -> Result<bool, Error> {
        Ok(self.permission_allows(reader, &scope)?.read)
    }
}
