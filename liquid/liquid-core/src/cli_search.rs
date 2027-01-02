use std::collections::{HashMap, HashSet};

use liquid_channel::{Failure, HITS_PER_ROUND, MAX_SEARCHED_HITS, PAGES_DEFAULT, PAGES_MAX};
use serde_json::{Value, json};

use crate::cli::{Call, Window, usage};
use crate::cli_page::page_json;
use crate::role::Scope;
use crate::search::{Found, IndexMatch, search_words, weight};
use crate::section_value::HIDDEN;
use crate::store::Store;
use crate::{
    Actor, AreaId, BlockId, Document, Error, MAX_FILTER_TEXT, PageId, Permission, Workspace,
};

const HITS_PER_PAGE_READ: usize = 10;
const UNSEARCHED: &str = "\u{10050}";

#[derive(Clone)]
enum Readable {
    RowPage(BlockId),
    Page(AreaId),
}

struct Weighed {
    kind: Found,
    weight: f64,
    page: PageId,
    id: String,
}

pub struct PageSearch {
    actor: Actor,
    words: Vec<String>,
    below: Option<HashSet<PageId>>,
    window: Window,
    kinds: std::array::IntoIter<Found, 2>,
    kind: Found,
    hits: std::vec::IntoIter<IndexMatch>,
    weighed: Vec<Weighed>,
    ordered: std::vec::IntoIter<Weighed>,
    rights: HashMap<Document, Option<Readable>>,
    rights_at: Option<(Permission, u64)>,
    looked: usize,
    left: usize,
    cut: bool,
    seen: HashSet<PageId>,
    counted: Vec<Weighed>,
    recheck: bool,
    changed: bool,
    retry: Option<Value>,
    shown: Vec<Value>,
}

impl PageSearch {
    fn more(&self) -> bool {
        self.counted.len() > self.window.end()
    }

    fn answer(&mut self) -> Value {
        let more = self.more();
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
        let words = search_words(&text.replace(UNSEARCHED, " "));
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
            weighed: Vec::new(),
            ordered: Vec::new().into_iter(),
            rights: HashMap::new(),
            rights_at: None,
            looked: 0,
            left: MAX_SEARCHED_HITS,
            cut: false,
            seen: HashSet::new(),
            counted: Vec::new(),
            recheck: false,
            changed: false,
            retry: Some(args.clone()),
            shown: Vec::new(),
        }))
    }

    pub fn search_on(&mut self, search: &mut PageSearch) -> Result<Option<Value>, Failure> {
        let permission = self.authority(&search.actor)?;
        let now = Some((permission.clone(), self.changes));
        if search.rights_at != now {
            search.changed |= search.rights_at.is_some();
            search.recheck |= !search.counted.is_empty();
            search.rights.clear();
            search.rights_at = now;
        }
        self.scanning(|w| {
            search.looked = 0;
            while search.looked < HITS_PER_ROUND {
                if search.more() {
                    w.recheck(&permission, search)?;
                    if search.more() {
                        return Ok(Some(search.answer()));
                    }
                }
                if let Some(hit) = search.ordered.next() {
                    search.looked += 1;
                    if !search.seen.contains(&hit.page) {
                        w.show(&permission, search, hit)?;
                    }
                } else if let Some(hit) = search.hits.next() {
                    let looked = w.weigh(&permission, search, hit)?;
                    search.looked += usize::from(looked);
                } else if !search.weighed.is_empty() {
                    let mut weighed = std::mem::take(&mut search.weighed);
                    weighed.sort_by(|a, b| {
                        b.weight.total_cmp(&a.weight).then_with(|| a.id.cmp(&b.id))
                    });
                    search.ordered = weighed.into_iter();
                } else if let Some(kind) = search.kinds.next() {
                    search.kind = kind;
                    search.hits = w.store.every_match(&search.words, kind)?.into_iter();
                } else {
                    if search.cut && search.changed {
                        let args = search.retry.take().ok_or(Error::Conflict)?;
                        *search = w
                            .page_search(&search.actor, &args)?
                            .ok_or(Error::Conflict)?;
                        search.retry = None;
                        return Ok(None);
                    }
                    w.recheck(&permission, search)?;
                    return Ok(Some(search.answer()));
                }
            }
            Ok(None)
        })
    }

    fn recheck(&mut self, permission: &Permission, search: &mut PageSearch) -> Result<(), Failure> {
        if search.recheck {
            search.recheck = false;
            search.shown.clear();
            search.seen.clear();
            for hit in std::mem::take(&mut search.counted) {
                self.show(permission, search, hit)?;
            }
        }
        Ok(())
    }

    fn weigh(
        &mut self,
        permission: &Permission,
        search: &mut PageSearch,
        hit: IndexMatch,
    ) -> Result<bool, Failure> {
        let Some(page) = hit.page else {
            return Ok(false);
        };
        let outside = |below: &HashSet<PageId>| !below.contains(&page);
        if search.seen.contains(&page) || search.below.as_ref().is_some_and(outside) {
            return Ok(false);
        }
        let known = search.rights.len();
        let table = match hit.table {
            None if search.kind == Found::Text => self.live_row_page(&page)?,
            hint => hint,
        };
        let readable = self.right_to(permission, search, &page, table.as_ref())?;
        if readable.is_none() {
            return Ok(search.rights.len() > known);
        }
        let Some(texts) =
            self.readable_texts(permission, search, search.kind, &page, &hit.id, false)?
        else {
            return Ok(true);
        };
        if search.left == 0 {
            search.cut = true;
            search.hits = Vec::new().into_iter();
            return Ok(true);
        }
        search.left -= 1;
        search.weighed.push(Weighed {
            kind: search.kind,
            weight: weight(&search.words, texts.iter().map(|(_, text)| text.as_str())),
            page,
            id: hit.id,
        });
        Ok(true)
    }

    fn show(
        &mut self,
        permission: &Permission,
        search: &mut PageSearch,
        hit: Weighed,
    ) -> Result<(), Failure> {
        let table = self.live_row_page(&hit.page)?;
        let entry = match self.right_to(permission, search, &hit.page, table.as_ref())? {
            Some(Readable::RowPage(table)) => Some(json!({
                "id": hit.page.to_string(),
                "title": self.row_page_title(&hit.page)?.unwrap_or_default(),
                "table": table.to_string(),
            })),
            Some(Readable::Page(area)) => {
                let entry = self.page_entry(&area, &hit.page)?;
                entry.map(|entry| page_json(&area, &entry))
            }
            None => None,
        };
        let Some(mut entry) = entry else {
            return Ok(());
        };
        let visible = (search.window.start..search.window.end()).contains(&search.counted.len());
        if search.changed || visible && hit.kind == Found::Text {
            let Some(texts) =
                self.readable_texts(permission, search, hit.kind, &hit.page, &hit.id, visible)?
            else {
                return Ok(());
            };
            if visible
                && hit.kind == Found::Text
                && let Some(text) = self.store.excerpt(&search.words, hit.kind, &texts)?
            {
                entry["text"] = json!(text.replace(UNSEARCHED, HIDDEN));
            }
        }
        if visible {
            search.shown.push(entry);
        }
        search.seen.insert(hit.page.clone());
        search.counted.push(hit);
        Ok(())
    }

    fn readable_texts(
        &mut self,
        permission: &Permission,
        search: &mut PageSearch,
        kind: Found,
        page: &PageId,
        id: &str,
        visible: bool,
    ) -> Result<Option<Vec<(String, String)>>, Error> {
        let block = BlockId::stored(id);
        let hidden = match kind {
            Found::Text => {
                search.looked += HITS_PER_PAGE_READ;
                self.hidden_values(permission, page, &block)
            }
            _ => Ok(Vec::new()),
        };
        let Ok(hidden) = hidden else {
            return Ok(None);
        };
        let texts = if hidden.is_empty() {
            let mut texts = self.store.indexed(kind, id)?;
            if visible
                && kind == Found::Text
                && texts
                    .iter()
                    .any(|(_, text)| text.contains(crate::section::VALUE))
            {
                let shown = self.section_search_texts(page, &block, &hidden, UNSEARCHED)?;
                if !shown.is_empty() {
                    texts = shown;
                }
            }
            if !search.changed {
                return Ok(Some(texts));
            }
            texts
        } else {
            self.section_search_texts(page, &block, &hidden, UNSEARCHED)?
        };
        for word in search.words.chunks(1) {
            if self.store.excerpt(word, kind, &texts)?.is_none() {
                return Ok(None);
            }
        }
        Ok(Some(texts))
    }

    fn right_to(
        &mut self,
        permission: &Permission,
        search: &mut PageSearch,
        page: &PageId,
        table: Option<&BlockId>,
    ) -> Result<Option<Readable>, Failure> {
        let key = match table {
            Some(table) => Document::Table(table.clone()),
            None => Document::Page(page.clone()),
        };
        if let Some(known) = search.rights.get(&key) {
            return Ok(known.clone());
        }
        let readable = self.readable(permission, page, table)?;
        search.rights.insert(key, readable.clone());
        Ok(readable)
    }

    fn readable(
        &mut self,
        permission: &Permission,
        page: &PageId,
        table: Option<&BlockId>,
    ) -> Result<Option<Readable>, Failure> {
        let (scope, place) = match table {
            Some(table) => (
                Scope::Table(table.clone()),
                Readable::RowPage(table.clone()),
            ),
            None => match self.listed_area(page)? {
                Some(area) => (Scope::Page(page.clone()), Readable::Page(area)),
                None => return Ok(None),
            },
        };
        match self.permission_allows(permission, &scope) {
            Ok(allows) => Ok(allows.read.then_some(place)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}
