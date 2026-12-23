use std::collections::{HashMap, HashSet};

use liquid_channel::{CODE_LINK, Failure, PAGES_DEFAULT, PAGES_MAX};
use serde_json::{Value, json};

use crate::cli::{Answer, Call, Window, answer, pick, usage};
use crate::role::Scope;
use crate::search::search_words;
use crate::store::Store;
use crate::{
    AreaId, BlockId, CapabilityRef, Created, Document, Error, Found, Mutation, PageEntry, PageId,
    Repository, RowId, SourceKind, Workspace, github_view, source_link,
};

const PRIVATE_AREA: &str = "Private";

fn page_json(area: &AreaId, page: &PageEntry) -> Value {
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
    ) -> Result<Vec<(AreaId, PageEntry)>, Failure> {
        let mut found = Vec::new();
        for area in self.areas()? {
            for page in self.pages(&area.id)? {
                if self.may_read(call, &Scope::Page(page.id.clone()))? {
                    found.push((area.id.clone(), page));
                }
            }
        }
        Ok(found)
    }

    pub(crate) fn pages_listed(&mut self, call: &Call) -> Answer {
        let holds = format!("pages lists at most {PAGES_MAX} Pages.");
        let window = call.window("pages", holds, PAGES_MAX, PAGES_DEFAULT)?;
        let below = match call.text("under")? {
            Some(under) => {
                let under = self.page_id(call, under)?;
                Some(self.pages_below(&under)?)
            }
            None => None,
        };
        if let Some(words) = call.text("search")? {
            return self.scanning(|w| w.pages_found(call, words, below.as_ref(), window));
        }
        let mut pages = self.readable_pages(call)?;
        pages.retain(|(_, page)| below.as_ref().is_none_or(|below| below.contains(&page.id)));
        let shown = pages.iter().skip(window.start).take(window.limit);
        let mut listed = json!({
            "pages": shown.map(|(area, page)| page_json(area, page)).collect::<Vec<_>>(),
            "count": pages.len(),
        });
        window.mark(&mut listed, window.end() < pages.len());
        Ok(listed)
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

    fn pages_found(
        &mut self,
        call: &Call,
        words: &str,
        below: Option<&HashSet<PageId>>,
        window: Window,
    ) -> Answer {
        if search_words(words).is_empty() {
            return Err(usage("pages --search takes at least one word."));
        }
        let mut titled = HashMap::new();
        for area in self.areas()? {
            for page in self.pages(&area.id)? {
                titled.insert(page.id.clone(), page_json(&area.id, &page));
            }
        }
        let wanted = window.end().saturating_add(1);
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for kind in [Found::Page, Found::Text] {
            let (mut looked, mut most) = (0, wanted.saturating_mul(2));
            while found.len() < wanted {
                let hits = self.search(words, kind, most)?;
                let all = hits.len() < most;
                for hit in hits.into_iter().skip(looked) {
                    let Some(page) = hit.page.or_else(|| PageId::parse(&hit.id)) else {
                        continue;
                    };
                    if !seen.insert(page.clone())
                        || below.is_some_and(|below| !below.contains(&page))
                    {
                        continue;
                    }
                    let entry = match titled.remove(&page) {
                        Some(entry) => Some(entry),
                        None => self.row_page_json(&page)?,
                    };
                    let Some(mut entry) = entry else {
                        continue;
                    };
                    if !self.may_read(call, &Scope::Page(page))? {
                        continue;
                    }
                    if kind == Found::Text {
                        entry["text"] = json!(hit.text);
                    }
                    found.push(entry);
                }
                if all {
                    break;
                }
                looked = most;
                most = most.saturating_mul(4);
            }
        }
        let more = found.len() >= wanted;
        let shown = found.into_iter().skip(window.start).take(window.limit);
        let mut listed = json!({"pages": shown.collect::<Vec<_>>()});
        window.mark(&mut listed, more);
        Ok(listed)
    }

    fn row_page_json(&mut self, page: &PageId) -> Result<Option<Value>, Failure> {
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
        let pages = self.readable_pages(call)?.into_iter();
        let found = pages.map(|(_, page)| (page.id, page.title)).collect();
        pick(given, "Page", found)
    }

    pub(crate) fn any_page_id(&mut self, call: &Call, given: &str) -> Result<PageId, Failure> {
        match self.row_page_id(call, given)? {
            Some(page) => Ok(page),
            None => self.page_id(call, given),
        }
    }

    fn row_page_id(&mut self, call: &Call, given: &str) -> Result<Option<PageId>, Failure> {
        if let Some(page) = PageId::parse(given)
            && self.live_row_page(&page)?.is_some()
        {
            let readable = self.may_read(call, &Scope::Page(page.clone()))?;
            return Ok(readable.then_some(page));
        }
        let Some(row) = RowId::parse(given) else {
            return Ok(None);
        };
        let mut found = Vec::new();
        for table in self.readable_tables(call)? {
            let place = self.visiting(Document::Table(table.id.clone()), |w| {
                w.place_of_row(&table.id, &row)
            })?;
            found.extend(place.map(|place| (place.page, given.to_owned())));
        }
        if found.is_empty() {
            return Ok(None);
        }
        pick(given, "row", found).map(Some)
    }

    pub(crate) fn page_read(&mut self, call: &Call) -> Answer {
        let page = self.any_page_id(call, call.required("page")?)?;
        let export = self.export_markdown_as(call.permission, &page, false)?;
        let left_out: Vec<Value> = export
            .left_out
            .iter()
            .map(|left| json!({"kind": left.kind.name(), "name": left.name}))
            .collect();
        let markdown = export.files.first().map_or("", |file| file.text.as_str());
        Ok(json!({"page": page.to_string(), "markdown": markdown, "left_out": left_out}))
    }

    pub(crate) fn page_new(&mut self, call: &mut Call) -> Answer {
        let title = call.required("title")?.to_owned();
        let (area, parent) = self.placement(call)?;
        let create = Mutation::CreatePage {
            id: None,
            area,
            parent,
            title,
        };
        let applied = self.write_as(call, create)?;
        let mut made = answer(&applied);
        if let Some(Created::Page(page)) = applied.created {
            made["page"] = json!(page.to_string());
        }
        Ok(made)
    }

    pub(crate) fn placement(
        &mut self,
        call: &mut Call,
    ) -> Result<(AreaId, Option<PageId>), Failure> {
        if let Some(given) = call.text("under")? {
            let page = self.page_id(call, given)?;
            return Ok((self.area_of(&page)?, Some(page)));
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
        Ok(answer(
            &self.write_as(call, Mutation::SetCodeText { code, text })?,
        ))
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
                let repository = Repository { owner, name };
                let tabs = self.source_tabs(&source.id)?.into_iter().map(|tab| {
                    let view = github_view(&repository, tab.list, &tab.setup.filters);
                    json!({
                        "id": tab.id.to_string(),
                        "list": tab.list.key(),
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
