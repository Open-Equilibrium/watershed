use std::collections::HashMap;
use std::fmt::Write;

use crate::markdown::Item;
use crate::section::TextMark;
use crate::source_repository::Repository;
use crate::source_tab::{SourceFilter, SourceList};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::workspace_markdown::source_reference;
use crate::{Error, PageId, Permission, SourceId};

const PARTLY: &str = " (filters partly shown on GitHub)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Qualifier {
    Search(String),
    Every,
    Dropped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubView {
    pub url: String,
    pub partly: bool,
}

pub fn qualifier(list: SourceList, filter: &SourceFilter) -> Qualifier {
    let value = filter.value.as_str();
    let search = |text: &str| Qualifier::Search(text.into());
    match (list, filter.field.as_str()) {
        (SourceList::PullRequests, "state") => match value {
            "open" => search("is:open"),
            "closed" => search("is:closed is:unmerged"),
            "merged" => search("is:merged"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::PullRequests, "involvement") => match value {
            "reviewing" => search("review-requested:@me"),
            "authored" => search("author:@me"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::PullRequests, "draft") => match value {
            "only" => search("draft:true"),
            "hide" => search("draft:false"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::PullRequests, "review") => match value {
            "approved" => search("review:approved"),
            "changes-requested" => search("review:changes_requested"),
            "review-required" => search("review:required"),
            "none" => search("review:none"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::PullRequests, "checks") => match value {
            "passing" => search("status:success"),
            "failing" => search("status:failure"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::Issues, "state") => match value {
            "open" => search("is:open"),
            "closed" => search("is:closed"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::Issues, "involvement") => match value {
            "assigned" => search("assignee:@me"),
            "authored" => search("author:@me"),
            "mentioned" => search("mentions:@me"),
            "all" => Qualifier::Every,
            _ => Qualifier::Dropped,
        },
        (SourceList::Issues, "labels") if !value.is_empty() && !value.contains('"') => {
            search(&format!("label:\"{value}\""))
        }
        (SourceList::Issues, "assignee") => match value {
            "me" => search("assignee:@me"),
            login
                if login
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) =>
            {
                search(&format!("assignee:{login}"))
            }
            _ => Qualifier::Dropped,
        },
        _ => Qualifier::Dropped,
    }
}

pub fn github_view(
    repository: &Repository,
    list: SourceList,
    filters: &[SourceFilter],
) -> GithubView {
    let base = format!(
        "https://github.com/{}/{}",
        repository.owner, repository.name
    );
    let partly = filters
        .iter()
        .any(|filter| qualifier(list, filter) == Qualifier::Dropped);
    let (page, kind) = match list {
        SourceList::PullRequests => ("pulls", "is:pr"),
        SourceList::Issues => ("issues", "is:issue"),
        SourceList::Branches => {
            return GithubView {
                url: format!("{base}/branches"),
                partly,
            };
        }
    };
    let mut terms = vec![kind.to_owned()];
    if !filters.iter().any(|filter| filter.field == "state") {
        terms.push("is:open".to_owned());
    }
    for filter in filters {
        if let Qualifier::Search(text) = qualifier(list, filter) {
            terms.push(text);
        }
    }
    GithubView {
        url: format!("{base}/{page}?q={}", query_value(&terms.join(" "))),
        partly,
    }
}

fn query_value(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            b' ' => encoded.push('+'),
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

fn link_of(marks: &[TextMark]) -> Option<String> {
    marks.iter().find_map(|mark| match mark {
        TextMark::Link(url) => Some(url.clone()),
        _ => None,
    })
}

pub struct CapabilityText {
    pub text: String,
    pub github: bool,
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
        for page in &content.pages {
            for item in self.page_items(&page.id, &Permission::Owner, &mut Vec::new())? {
                let Item::Line(line) = item else {
                    continue;
                };
                for (_, marks) in &line.runs {
                    if let Some(link) = link_of(marks).as_deref().and_then(source_reference)
                        && !found.contains(&link.source)
                    {
                        found.push(link.source);
                    }
                }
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
            for index in 0..line.runs.len() {
                let Some(url) = link_of(&line.runs[index].1) else {
                    continue;
                };
                let Some(view) = self.github_link(&url)? else {
                    continue;
                };
                let continues = line
                    .runs
                    .get(index + 1)
                    .and_then(|(_, marks)| link_of(marks))
                    .as_deref()
                    == Some(url.as_str());
                if view.partly && !continues {
                    line.runs[index].0.push_str(PARTLY);
                }
                targets.insert(url, view.url);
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
