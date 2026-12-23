use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT};
use sha2::{Digest, Sha256};

use crate::model::{self, PAGES};
use crate::store::Store;
use crate::template::{Copied, Definition};
use crate::template_brought::Becomes;
use crate::template_file::TemplateFile;
use crate::template_read::Threads;
use crate::template_write::Spot;
use crate::workspace::{Workspace, Written};
use crate::{AreaId, Changed, Document, Error, PageId};

pub(crate) const FILES: [(&str, &str); 3] = [
    (
        "ticket-board",
        include_str!("../templates/ticket-board.json"),
    ),
    ("crm", include_str!("../templates/crm.json")),
    (
        "content-calendar",
        include_str!("../templates/content-calendar.json"),
    ),
];

fn removal(key: &str) -> String {
    format!("removed-template/{key}")
}

pub(crate) const FROM_LIQUID: &str = "from-liquid";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateEntry {
    pub id: PageId,
    pub title: String,
    pub icon: String,
    pub area: Option<AreaId>,
    pub removed: bool,
}

pub(crate) enum Shipped {
    Page(PageId),
    File(TemplateFile),
}

fn id_of(key: &str) -> PageId {
    let mut hasher = Sha256::new();
    hasher.update(format!("liquid-template/{key}"));
    let hex: String = hasher.finalize()[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    PageId::stored(&hex)
}

fn file_of(template: &PageId) -> Option<(&'static str, &'static str)> {
    FILES.into_iter().find(|(key, _)| id_of(key) == *template)
}

pub(crate) fn title_of(template: &PageId) -> Option<String> {
    let (_, text) = file_of(template)?;
    Some(TemplateFile::parse(text).ok()?.title)
}

fn is_removed(doc: &AutoCommit, key: &str) -> bool {
    model::flag(doc, &ROOT, &removal(key))
}

impl<S: Store> Workspace<S> {
    pub fn templates(&mut self) -> Result<Vec<TemplateEntry>, Error> {
        let mut listed = Vec::new();
        let mut changed = Vec::new();
        for area in self.areas()? {
            let doc = self.doc(&Document::Area(area.id.clone()))?;
            changed.extend(
                model::sorted(doc, PAGES)
                    .iter()
                    .filter_map(|entry| entry.get(FROM_LIQUID).map(str::to_owned)),
            );
            let pages = model::pages(doc)
                .into_iter()
                .filter(|page| page.template && page.parent.is_none());
            listed.extend(pages.map(|page| TemplateEntry {
                id: page.id,
                title: page.title,
                icon: page.icon,
                area: Some(area.id.clone()),
                removed: false,
            }));
        }
        for (key, text) in FILES {
            if changed.iter().any(|known| known == key) {
                continue;
            }
            let file = TemplateFile::parse(text)?;
            listed.push(TemplateEntry {
                id: id_of(key),
                title: file.title,
                icon: file.icon,
                area: None,
                removed: is_removed(self.doc(&Document::Workspace)?, key),
            });
        }
        Ok(listed)
    }

    pub(crate) fn changed_template(&mut self, key: &str) -> Result<Option<PageId>, Error> {
        for area in self.areas()? {
            let doc = self.doc(&Document::Area(area.id))?;
            let page = model::sorted(doc, PAGES)
                .into_iter()
                .find(|entry| entry.get(FROM_LIQUID) == Some(key));
            if let Some(page) = page {
                return Ok(Some(PageId::stored(&page.id)));
            }
        }
        Ok(None)
    }

    pub(crate) fn template_origin(&mut self, template: &PageId) -> Result<Shipped, Error> {
        let Some((key, text)) = file_of(template) else {
            return Ok(Shipped::Page(template.clone()));
        };
        if let Some(page) = self.changed_template(key)? {
            return Ok(Shipped::Page(page));
        }
        if is_removed(self.doc(&Document::Workspace)?, key) {
            return Err(Error::NotFound);
        }
        TemplateFile::parse(text).map(Shipped::File)
    }

    pub(crate) fn template_about(&mut self, template: &PageId) -> Result<String, Error> {
        Ok(match self.template_origin(template)? {
            Shipped::File(file) => file.about,
            Shipped::Page(_) => String::new(),
        })
    }

    pub(crate) fn template_definition(
        &mut self,
        template: &PageId,
        id: PageId,
        becomes: &Becomes,
    ) -> Result<Definition, Error> {
        match self.template_origin(template)? {
            Shipped::File(file) => file.definition(&self.device, id),
            Shipped::Page(page) => {
                let with: Copied = self.brought(&page)?;
                self.read_definition(&page, &with, Threads::LeftOut, id, becomes)
            }
        }
    }

    pub(crate) fn write_edit_template(
        &mut self,
        template: &PageId,
        area: &AreaId,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let (key, _) = file_of(template).ok_or(Error::NotFound)?;
        let Shipped::File(file) = self.template_origin(template)? else {
            return Err(Error::NoChange);
        };
        let id = id.map_or_else(PageId::new, |id| Ok(id.clone()))?;
        let parts = file.definition(&self.device, id.clone())?;
        let spot = Spot::Page {
            area,
            parent: None,
            after: None,
            template: true,
        };
        let mut written = self.write_definition(parts, spot)?;
        written.changed.push(Changed::Templates);
        let doc = self.doc(&Document::Area(area.clone()))?;
        let entry = model::live(doc, PAGES, id.as_str()).ok_or(Error::NotFound)?;
        doc.put(&entry, FROM_LIQUID, key)?;
        Ok(written)
    }

    pub(crate) fn write_template_removed(
        &mut self,
        template: &PageId,
        removed: bool,
    ) -> Result<Written, Error> {
        let (key, _) = file_of(template).ok_or(Error::NotFound)?;
        if self.changed_template(key)?.is_some() {
            return Err(Error::NotAllowed);
        }
        if is_removed(self.doc(&Document::Workspace)?, key) == removed {
            return Err(Error::NoChange);
        }
        let mut written = self.keep_removed(key, removed)?;
        if removed {
            let title = title_of(template).unwrap_or_default();
            self.template_deleted(&[(template.clone(), title)], &mut written)?;
        }
        Ok(written)
    }

    pub(crate) fn keep_removed(&mut self, key: &str, removed: bool) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        doc.put(ROOT, removal(key), removed)?;
        Ok(Written::new(Document::Workspace, Changed::Templates))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::random_bytes;

    #[test]
    fn every_template_of_liquid_is_whole() {
        for (key, text) in FILES {
            let device = automerge::ActorId::from(&random_bytes().unwrap()[..]);
            let made = TemplateFile::parse(text)
                .and_then(|file| file.definition(&device, PageId::new().unwrap()));
            assert!(made.is_ok(), "{key}: {:?}", made.err());
        }
    }

    #[test]
    fn a_field_or_an_option_is_no_table_in_a_template_file() {
        let whole = r#"{"title": "Tasks", "about": "", "tables": [{"id": "tasks", "name": "Tasks",
            "fields": [{"id": "name", "name": "Name", "kind": "Text"},
                {"id": "status", "name": "Status", "kind": "Select",
                    "options": [{"id": "open", "name": "Open", "color": 1}]},
                {"id": "after", "name": "After", "kind": "Link", "table": "tasks"}]}],
            "views": [{"title": "All tasks", "table": "tasks"},
                {"title": "How many", "chart": {"kind": "Bar",
                    "source": {"Table": "@tasks"}, "group": null, "value": "Count"}}],
            "automations": [{"name": "Again", "trigger": {"RowAdded": "@tasks"},
                "conditions": [], "steps": []}]}"#;
        let read = |text: &str| {
            let device = automerge::ActorId::from(&random_bytes().unwrap()[..]);
            let file = TemplateFile::parse(text)?;
            file.definition(&device, PageId::new().unwrap()).map(drop)
        };
        read(whole).unwrap();
        let (view, link) = ("\"All tasks\", \"table\": ", "\"Link\", \"table\": ");
        let (chart, trigger) = ("{\"Table\": \"@", "{\"RowAdded\": \"@");
        let wrong = [
            (format!("{view}\"tasks"), "the View “All tasks”"),
            (format!("{link}\"tasks"), "the field “tasks.after”"),
            (format!("{chart}tasks"), "the View “How many”"),
            (format!("{trigger}tasks"), "the Automation “Again”"),
        ];
        for (given, place) in wrong {
            for other in [".status", ".status.open"] {
                let text = whole.replace(&given, &format!("{given}{other}"));
                assert_ne!(text, whole);
                let refused = read(&text).unwrap_err();
                assert!(
                    matches!(&refused, Error::Refused(why) if why.contains(place)),
                    "{given}{other}: {refused:?}"
                );
            }
        }
    }
}
