use std::collections::{HashMap, HashSet};

use liquid_channel::{CODE_LINK, Failure, LINKS_DEFAULT, LINKS_MAX, PAGES_DEFAULT, PAGES_MAX};
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, pick, usage};
use crate::model::{self, PAGES, live};
use crate::page_edit;
use crate::role::Scope;
use crate::section_value::NOT_COMPUTED;
use crate::store::Store;
use crate::workspace_markdown::linked_page;
use crate::{
    ActionId, Area, AreaId, BlockId, BlockKind, CapabilityRef, Created, Document, Error, LinkKind,
    Mutation, PageEntry, PageId, Passage, RowId, SourceKind, SourceRepository, TemplateEntry,
    Workspace, github_view, source_link,
};

const PRIVATE_AREA: &str = "Private";

pub(crate) fn page_json(area: &AreaId, page: &PageEntry) -> Value {
    let mut entry = json!({
        "id": page.id.to_string(),
        "title": page.title,
        "area": area.to_string(),
    });
    if let Some(parent) = &page.parent {
        entry["parent"] = json!(parent.to_string());
    }
    entry
}

impl<S: Store> Workspace<S> {
    pub(crate) fn readable_pages(
        &mut self,
        call: &Call,
        wanted: impl Fn(&PageEntry) -> bool,
    ) -> Result<Vec<(AreaId, PageEntry)>, Failure> {
        let mut found = Vec::new();
        for area in self.areas()? {
            let reads = self.reads_pages(call.permission, &area.id)?;
            let pages = self.pages(&area.id)?.into_iter();
            let read = pages.filter(|page| wanted(page) && reads(page));
            found.extend(read.map(|page| (area.id.clone(), page)));
        }
        Ok(found)
    }

    pub(crate) fn readable_page(&mut self, call: &Call, page: &PageId) -> Result<bool, Failure> {
        let area = match self.area_of(page) {
            Ok(area) => area,
            Err(Error::NotFound) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let shown =
            self.row_of(page)?.is_some() || self.areas()?.iter().any(|known| known.id == area);
        Ok(shown && self.may_read(call, &Scope::Page(page.clone()))?)
    }

    pub(crate) fn read_when_deleted(
        &mut self,
        call: &Call,
        page: &PageId,
    ) -> Result<bool, Failure> {
        if self.page_lives(page)? {
            return Ok(false);
        }
        let Some((area, _)) = self.any_page(page) else {
            return Ok(false);
        };
        let doc = self.doc(&Document::Area(area.clone()))?;
        let Some(entry) = model::any_page(doc, page) else {
            return Ok(false);
        };
        Ok(self.reads_pages(call.permission, &area)?(&entry))
    }

    pub(crate) fn pages_listed(&mut self, call: &Call) -> Answer {
        if let Some(mut search) = self.page_search(call.actor, call.args)? {
            loop {
                if let Some(answer) = self.search_on(&mut search)? {
                    return Ok(answer);
                }
            }
        }
        let holds = format!("pages lists at most {PAGES_MAX} Pages.");
        let window = call.window("pages", holds, PAGES_MAX, PAGES_DEFAULT)?;
        let below = self.below(call)?;
        let wanted = |page: &PageEntry| below.as_ref().is_none_or(|below| below.contains(&page.id));
        let pages = self.readable_pages(call, wanted)?;
        let shown = pages.iter().skip(window.start).take(window.limit);
        let mut listed = json!({
            "pages": shown.map(|(area, page)| page_json(area, page)).collect::<Vec<_>>(),
            "count": pages.len(),
        });
        window.mark(&mut listed, window.end() < pages.len());
        Ok(listed)
    }

    pub(crate) fn below(&mut self, call: &Call) -> Result<Option<HashSet<PageId>>, Failure> {
        let Some(under) = call.text("under")? else {
            return Ok(None);
        };
        let under = self.page_id(call, under)?;
        self.pages_below(&under).map(Some)
    }

    pub(crate) fn listed_area(&mut self, page: &PageId) -> Result<Option<AreaId>, Failure> {
        for area in self.areas()? {
            let doc = self.doc(&Document::Area(area.id.clone()))?;
            if live(doc, PAGES, page.as_str()).is_some() {
                return Ok(Some(area.id));
            }
        }
        Ok(None)
    }

    fn pages_below(&mut self, page: &PageId) -> Result<HashSet<PageId>, Failure> {
        let area = self.area_of(page)?;
        let mut children: HashMap<PageId, Vec<PageId>> = HashMap::new();
        for page in self.pages(&area)? {
            if let Some(parent) = page.parent {
                children.entry(parent).or_default().push(page.id);
            }
        }
        let mut below = HashSet::new();
        let mut open = vec![page.clone()];
        while let Some(page) = open.pop() {
            for child in children.remove(&page).unwrap_or_default() {
                below.insert(child.clone());
                open.push(child);
            }
        }
        Ok(below)
    }

    pub(crate) fn row_page_json(&mut self, page: &PageId) -> Result<Option<Value>, Failure> {
        let Some(table) = self.live_row_page(page)? else {
            return Ok(None);
        };
        let title = self.row_page_title(page)?.unwrap_or_default();
        Ok(Some(json!({
            "id": page.to_string(),
            "title": title,
            "table": table.to_string(),
        })))
    }

    pub(crate) fn page_id(&mut self, call: &Call, given: &str) -> Result<PageId, Failure> {
        if let Some(page) = PageId::parse(given)
            && self.any_page(&page).is_some()
            && self.readable_page(call, &page)?
        {
            return Ok(page);
        }
        let named = self.readable_pages(call, |page| page.title == given)?;
        let found = named.into_iter().map(|(_, page)| (page.id, page.title));
        pick(given, "Page", found.collect())
    }

    pub(crate) fn any_page_id(&mut self, call: &Call, given: &str) -> Result<PageId, Failure> {
        let linked = linked_page(given);
        if let Some(page) = PageId::parse(linked.unwrap_or(given))
            && self.readable_page(call, &page)?
        {
            return Ok(page);
        }
        if linked.is_some() {
            return pick(given, "Page", Vec::<(PageId, String)>::new());
        }
        match self.page_of_row(call, given)? {
            Some(page) => Ok(page),
            None => self.page_id(call, given),
        }
    }

    pub(crate) fn page_of_row(
        &mut self,
        call: &Call,
        given: &str,
    ) -> Result<Option<PageId>, Failure> {
        let mut named = Vec::new();
        if let Some(row) = RowId::parse(given) {
            let tables = self.readable_tables(call)?.into_iter();
            named.extend(tables.map(|table| (table.id, row.clone())));
        } else {
            for (table, row) in self.rows_with_id(given)? {
                if self.may_read(call, &Scope::Table(table.clone()))? {
                    named.push((table, row));
                }
            }
        }
        let mut found = Vec::new();
        for (table, row) in named {
            let place = self.visiting(Document::Table(table.clone()), |w| {
                w.place_of_row(&table, &row)
            })?;
            if let Some(place) = place
                && self.may_read(call, &Scope::Table(place.table))?
            {
                found.push((place.page, given.to_owned()));
            }
        }
        if found.is_empty() {
            return Ok(None);
        }
        pick(given, "row", found).map(Some)
    }

    pub(crate) fn page_read(&mut self, call: &Call) -> Answer {
        let page = self.any_page_id(call, call.required("page")?)?;
        let version = self.page_version(&page)?;
        let charts = self.charts_listed(&page)?;
        let (markdown, left_out) = self.page_markdown(call.permission, &page)?;
        let left_out: Vec<Value> = left_out
            .iter()
            .map(|left| json!({"kind": left.kind.name(), "name": left.name}))
            .collect();
        let mut answer = json!({
            "page": page.to_string(),
            "version": version.map(|version| version.to_string()),
            "markdown": markdown,
            "left_out": left_out,
            "charts": charts,
        });
        if call.is_set("linked-from")? {
            let holds = format!("page read lists at most {LINKS_MAX} links.");
            let window = call.window("page read", holds, LINKS_MAX, LINKS_DEFAULT)?;
            let found = self.linked_from(call.permission, &page, window.start, window.limit)?;
            let links = found.links.into_iter().map(|link| {
                let title = match link.kind {
                    LinkKind::Field => format!("{} · {}", link.title, link.context),
                    _ => link.title,
                };
                let kind = link.kind.name();
                let mut shown =
                    json!({"id": link.id, "title": title, "kind": kind, "sentence": link.sentence});
                if link.kind == LinkKind::Comment {
                    shown["comment"] = json!(link.block);
                }
                shown
            });
            answer["linked_from"] = links.collect();
            answer["count"] = json!(found.count);
            window.mark(&mut answer, found.more);
        }
        if self.has_uncomputed(&page)? {
            answer["problem"] = json!(NOT_COMPUTED);
        }
        Ok(answer)
    }

    pub(crate) fn page_edit(&mut self, call: &mut Call) -> Answer {
        let page = self.any_page_id(call, call.required("page")?)?;
        let read = ActionId::parse(call.required("version")?)
            .ok_or_else(|| usage("--version takes the version that page read gave."))?;
        let passages: Vec<Passage> = serde_json::from_str(call.required("text")?)
            .map_err(|_| usage("page edit takes [{\"old\": text, \"new\": text}] on stdin."))?;
        let mut hidden = Vec::new();
        let views = self.views(&page, 0, usize::MAX)?;
        let tables = views.iter().any(|view| view.kind == BlockKind::Database);
        if tables || self.row_of(&page)?.is_some() {
            let (read, _) = self.page_markdown(call.permission, &page)?;
            page_edit::each_stands_once(read, &passages)?;
        }
        for view in views {
            if view.kind == BlockKind::Section {
                hidden.extend(self.hidden_values(call.permission, &page, &view.block)?);
            }
        }
        for passage in &passages {
            for target in crate::text_mention::targets(&passage.new) {
                self.hide_mention(call.permission, &target, &mut hidden)?;
            }
        }
        let newer = self.newer_than(&page, &read);
        let covered = newer.is_ok_and(|newer| newer.is_empty());
        let removed = self.values_removed(&page, &passages, &hidden).unwrap_or(0);
        let allows = self.permission_allows(call.permission, &Scope::Page(page.clone()))?;
        if allows.propose && !allows.apply {
            self.passages_fit(&page, &read, &passages, &hidden)?;
        }
        let edit = Mutation::EditPage {
            page,
            read,
            passages,
            hidden,
        };
        let applied = self.write_as(call, edit)?;
        let mut done = answer(&applied);
        if removed > 0 {
            let values = if removed == 1 { "value" } else { "values" };
            done["removed"] = json!(format!("{removed} calculated {values}"));
        }
        if done.get("proposal").is_some() {
            return Ok(done);
        }
        if covered {
            done["version"] = json!(applied.action.to_string());
        } else {
            done["read_again"] = json!(true);
        }
        Ok(done)
    }

    pub(crate) fn page_new(&mut self, call: &mut Call) -> Answer {
        let title = call.required("title")?.to_owned();
        let template = match call.text("template")? {
            Some(given) => Some(self.template_id(call, given)?),
            None => None,
        };
        let (area, parent) = self.placement(call)?;
        let create = match template {
            Some(template) => Mutation::CreatePageFrom {
                area,
                parent,
                template,
                title: Some(title),
                id: None,
            },
            None => Mutation::CreatePage {
                table: None,
                id: None,
                area,
                parent,
                title,
            },
        };
        let applied = self.write_as(call, create)?;
        let mut made = answer(&applied);
        if let Some(Created::Page(page)) = applied.created {
            made["page"] = json!(page.to_string());
        }
        Ok(made)
    }

    fn usable_templates(&mut self, call: &Call) -> Result<Vec<TemplateEntry>, Failure> {
        let mut usable = Vec::new();
        for entry in self.templates()?.into_iter().filter(|entry| !entry.removed) {
            let copying = self.copying(entry.origin()?, None, false)?;
            match self.check_copied(call.permission, copying) {
                Ok(_) => usable.push(entry),
                Err(Error::Denied { .. }) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(usable)
    }

    pub(crate) fn template_id(&mut self, call: &Call, given: &str) -> Result<PageId, Failure> {
        let usable = self.usable_templates(call)?.into_iter();
        let found = usable.map(|entry| (entry.id, entry.title)).collect();
        pick(given, "template", found)
    }

    pub(crate) fn templates_listed(&mut self, call: &Call) -> Answer {
        let mut listed = Vec::new();
        for entry in self.usable_templates(call)? {
            let makes = self.preview_of(entry.origin()?)?;
            let tables = makes.tables.into_iter().map(|table| table.name);
            listed.push(json!({
                "id": entry.id.to_string(),
                "title": entry.title,
                "about": makes.about,
                "area": entry.area.map(|area| area.to_string()),
                "tables": tables.collect::<Vec<_>>(),
                "templates": makes.templates,
                "shares": makes.shared,
                "automations": makes.automations,
            }));
        }
        Ok(Value::Array(listed))
    }

    pub(crate) fn readable_areas(&mut self, call: &Call) -> Result<Vec<Area>, Failure> {
        let mut found = Vec::new();
        for area in self.areas()? {
            if self.may_read(call, &Scope::Area(area.id.clone()))? {
                found.push(area);
            }
        }
        Ok(found)
    }

    pub(crate) fn areas_listed(&mut self, call: &Call) -> Answer {
        let areas = self.readable_areas(call)?;
        let areas = areas.iter();
        Ok(areas
            .map(|area| json!({"id": area.id.to_string(), "name": area.name}))
            .collect())
    }

    pub(crate) fn placement(
        &mut self,
        call: &mut Call,
    ) -> Result<(AreaId, Option<PageId>), Failure> {
        match (call.text("under")?, call.text("area")?) {
            (Some(_), Some(_)) => return Err(usage("--under and --area do not go together.")),
            (Some(given), None) => {
                let page = self.page_id(call, given)?;
                return Ok((self.area_of(&page)?, Some(page)));
            }
            (None, Some(given)) => {
                let areas = self.readable_areas(call)?.into_iter();
                let named = areas.map(|area| (area.id, area.name)).collect();
                return Ok((pick(given, "area", named)?, None));
            }
            (None, None) => {}
        }
        if let Some(area) = self.areas()?.into_iter().next() {
            return Ok((area.id, None));
        }
        let create = Mutation::CreateArea {
            id: None,
            name: PRIVATE_AREA.into(),
        };
        match self.write_as(call, create)?.created {
            Some(Created::Area(area)) => Ok((area, None)),
            _ => Err(Failure::new("failed", "Liquid could not make an area.")),
        }
    }

    fn code_id(&mut self, call: &Call) -> Result<BlockId, Failure> {
        let given = call.required("code")?;
        let given = given.strip_prefix(CODE_LINK).unwrap_or(given);
        let mut found = Vec::new();
        if let Some(content) = self.capability_content()?
            && self.may_read(call, &Scope::Area(content.area.clone()))?
        {
            for held in content.items {
                if let CapabilityRef::Code(code) = held.id {
                    found.push((code, held.name));
                }
            }
        }
        pick(given, "Code document", found)
    }

    pub(crate) fn code_read(&mut self, call: &Call) -> Answer {
        let code = self.code_id(call)?;
        let text = self.code_text(&code)?;
        let (_, name) = self
            .capability_label(&CapabilityRef::Code(code.clone()))?
            .ok_or(Error::NotFound)?;
        Ok(json!({"code": code.to_string(), "name": name, "text": text}))
    }

    pub(crate) fn code_set(&mut self, call: &mut Call) -> Answer {
        let code = self.code_id(call)?;
        let text = call.required("text")?.to_owned();
        let based_on = None;
        let set = Mutation::SetCodeText {
            code,
            text,
            based_on,
        };
        Ok(answer(&self.write_as(call, set)?))
    }

    pub(crate) fn sources_listed(&mut self, call: &Call) -> Answer {
        let mut listed = Vec::new();
        for area in self.areas()? {
            for source in self.sources(&area.id)? {
                let SourceKind::Repository { owner, name } = source.kind else {
                    continue;
                };
                if !self.may_read(call, &Scope::Source(source.id.clone()))? {
                    continue;
                }
                let repository = SourceRepository { owner, name };
                let tabs = self.source_tabs(&source.id)?.into_iter().map(|tab| {
                    let view = github_view(&repository, tab.list, &tab.setup.filters);
                    json!({
                        "id": tab.id.to_string(),
                        "list": tab.list.word(),
                        "name": tab.name,
                        "link": source_link(&source.id, tab.list, &tab.id),
                        "url": view.url,
                        "partly": view.partly,
                    })
                });
                listed.push(json!({
                    "id": source.id.to_string(),
                    "name": source.name,
                    "tabs": tabs.collect::<Vec<_>>(),
                    "repository": format!("{}/{}", repository.owner, repository.name),
                }));
            }
        }
        Ok(Value::Array(listed))
    }
}
