use std::collections::HashSet;

use liquid_channel::{Failure, HITS_PER_ROUND, MAX_SEARCHED_HITS, PAGES_DEFAULT, PAGES_MAX};
use serde_json::{Value, json};

use crate::cli::{Call, Window, usage};
use crate::cli_page::page_json;
use crate::role::Scope;
use crate::search::{Found, IndexMatch, search_words};
use crate::store::Store;
use crate::{Actor, Error, MAX_FILTER_TEXT, PageId, Permission, Workspace};

pub struct PageSearch {
    actor: Actor,
    words: Vec<String>,
    below: Option<HashSet<PageId>>,
    window: Window,
    kinds: std::array::IntoIter<Found, 2>,
    kind: Found,
    hits: std::vec::IntoIter<IndexMatch>,
    left: usize,
    cut: bool,
    seen: HashSet<PageId>,
    found: usize,
    shown: Vec<Value>,
}

impl PageSearch {
    fn answer(&mut self) -> Value {
        let more = self.found > self.window.end();
        let mut listed = json!({"pages": std::mem::take(&mut self.shown)});
        self.window.mark(&mut listed, more);
        if self.cut && !more {
            listed["complete"] = json!(false);
        }
        listed
    }
}

impl<S: Store> Workspace<S> {
    pub fn page_search(
        &mut self,
        actor: &Actor,
        args: &Value,
    ) -> Result<Option<PageSearch>, Failure> {
        let call = &Call {
            permission: &self.authority(actor)?,
            actor,
            args,
            changed: &mut Vec::new(),
        };
        let Some(text) = call.text("search")? else {
            return Ok(None);
        };
        let words = search_words(text);
        if words.is_empty() {
            return Err(usage("pages --search takes at least one word."));
        }
        if text.chars().count() > MAX_FILTER_TEXT {
            return Err(Failure::limit(
                "limit",
                format!("pages --search takes at most {MAX_FILTER_TEXT} characters."),
                MAX_FILTER_TEXT,
                Some("pages"),
            ));
        }
        let holds = format!("pages lists at most {PAGES_MAX} Pages.");
        let window = call.window("pages", holds, PAGES_MAX, PAGES_DEFAULT)?;
        if window.start >= MAX_SEARCHED_HITS {
            return Err(usage("The cursor is not one from pages."));
        }
        Ok(Some(PageSearch {
            actor: actor.clone(),
            words,
            below: self.below(call)?,
            window,
            kinds: [Found::Page, Found::Text].into_iter(),
            kind: Found::Page,
            hits: Vec::new().into_iter(),
            left: MAX_SEARCHED_HITS,
            cut: false,
            seen: HashSet::new(),
            found: 0,
            shown: Vec::new(),
        }))
    }

    pub fn search_on(&mut self, search: &mut PageSearch) -> Result<Option<Value>, Failure> {
        let permission = self.authority(&search.actor)?;
        self.scanning(|w| {
            for _ in 0..HITS_PER_ROUND {
                if search.found > search.window.end() {
                    return Ok(Some(search.answer()));
                }
                let Some(hit) = w.next_match(search)? else {
                    return Ok(Some(search.answer()));
                };
                w.look_at(&permission, search, &hit)?;
            }
            Ok(None)
        })
    }

    fn next_match(&mut self, search: &mut PageSearch) -> Result<Option<IndexMatch>, Failure> {
        loop {
            if let Some(hit) = search.hits.next() {
                return Ok(Some(hit));
            }
            let Some(kind) = search.kinds.next() else {
                return Ok(None);
            };
            let mut hits = self.store.matched(&search.words, kind, search.left + 1)?;
            search.cut |= hits.len() > search.left;
            hits.truncate(search.left);
            search.left -= hits.len();
            search.kind = kind;
            search.hits = hits.into_iter();
        }
    }

    fn look_at(
        &mut self,
        permission: &Permission,
        search: &mut PageSearch,
        hit: &IndexMatch,
    ) -> Result<(), Failure> {
        let Some(page) = &hit.page else {
            return Ok(());
        };
        if !search.seen.insert(page.clone())
            || search
                .below
                .as_ref()
                .is_some_and(|below| !below.contains(page))
        {
            return Ok(());
        }
        let Some(mut entry) = self.readable_entry(permission, page, hit)? else {
            return Ok(());
        };
        let at = search.found;
        search.found += 1;
        if (search.window.start..search.window.end()).contains(&at) {
            if search.kind == Found::Text
                && let Some(text) = self
                    .store
                    .matched_text(&search.words, search.kind, &hit.id)?
            {
                entry["text"] = json!(text);
            }
            search.shown.push(entry);
        }
        Ok(())
    }

    fn readable_entry(
        &mut self,
        permission: &Permission,
        page: &PageId,
        hit: &IndexMatch,
    ) -> Result<Option<Value>, Failure> {
        let (scope, area) = match &hit.table {
            Some(table) => (Scope::Table(table.clone()), None),
            None => match self.listed_area(page)? {
                Some(area) => (Scope::Page(page.clone()), Some(area)),
                None => return Ok(None),
            },
        };
        match self.permission_allows(permission, &scope) {
            Ok(allows) if allows.read => {}
            Ok(_) | Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        match area {
            Some(area) => {
                let entry = self.page_entry(&area, page)?;
                Ok(entry.map(|entry| page_json(&area, &entry)))
            }
            None => self.row_page_json(page),
        }
    }
}
