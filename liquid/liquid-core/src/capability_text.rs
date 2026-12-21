use std::collections::HashMap;

use crate::markdown::Item;
use crate::repository_link::{GithubView, github_view};
use crate::section::TextMark;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::workspace_markdown::source_reference;
use crate::{Error, PageId, Permission, SourceId};

const PARTLY: &str = " (filters partly shown on GitHub)";

fn link_of(marks: &[TextMark]) -> Option<&str> {
    marks.iter().find_map(|mark| match mark {
        TextMark::Link(url) => Some(url.as_str()),
        _ => None,
    })
}

pub(crate) struct CapabilityText {
    pub(crate) text: String,
    github: bool,
}

impl<S: Store> Workspace<S> {
    pub fn capability_github_links(&mut self, page: &PageId) -> Result<bool, Error> {
        Ok(self.capability_text(page)?.github)
    }

    pub(crate) fn capability_sources(&mut self) -> Result<Vec<SourceId>, Error> {
        let Some(content) = self.capability_content()? else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for page in content.items.iter().filter_map(|held| held.id.page().ok()) {
            for item in self.page_items(page, &Permission::Owner, &mut Vec::new())? {
                let Item::Line(line) = item else {
                    continue;
                };
                let links = line.runs.iter().filter_map(|(_, marks)| link_of(marks));
                found.extend(links.filter_map(source_reference).map(|link| link.source));
            }
        }
        Ok(found)
    }

    pub(crate) fn capability_text(&mut self, page: &PageId) -> Result<CapabilityText, Error> {
        let mut items = self.page_items(page, &Permission::Owner, &mut Vec::new())?;
        let mut targets: HashMap<String, String> = HashMap::new();
        for item in &mut items {
            let Item::Line(line) = item else {
                continue;
            };
            let links: Vec<_> = line
                .runs
                .iter()
                .map(|(_, marks)| link_of(marks).map(str::to_owned))
                .collect();
            for (at, url) in links.iter().enumerate() {
                let Some(url) = url else { continue };
                let Some(view) = self.github_link(url)? else {
                    continue;
                };
                let continues = links.get(at + 1).and_then(Option::as_ref) == Some(url);
                if view.partly && !continues {
                    line.runs[at].0.push_str(PARTLY);
                }
                targets.insert(url.clone(), view.url);
            }
        }
        let github = !targets.is_empty();
        let text = crate::markdown::write(None, &items, &|url: &str| {
            targets.get(url).cloned().unwrap_or_else(|| url.to_owned())
        });
        Ok(CapabilityText { text, github })
    }

    fn github_link(&mut self, url: &str) -> Result<Option<GithubView>, Error> {
        let Some(link) = source_reference(url) else {
            return Ok(None);
        };
        let tabs = match self.source_tabs(&link.source) {
            Ok(tabs) => tabs,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(tab) = tabs
            .into_iter()
            .find(|tab| tab.id == link.tab && tab.list == link.list)
        else {
            return Ok(None);
        };
        let repository = self.repository_of(&link.source)?;
        Ok(Some(github_view(&repository, tab.list, &tab.setup.filters)))
    }
}
