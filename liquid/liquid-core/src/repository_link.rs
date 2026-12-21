use std::fmt::Write;

use crate::source_repository::Repository;
use crate::source_tab::{SourceFilter, SourceList};

type Terms = &'static [(&'static str, &'static str)];

const TERMS: &[(SourceList, &str, Terms)] = &[
    (
        SourceList::PullRequests,
        "state",
        &[
            ("open", "is:open"),
            ("closed", "is:closed is:unmerged"),
            ("merged", "is:merged"),
            ("all", ""),
        ],
    ),
    (
        SourceList::PullRequests,
        "involvement",
        &[
            ("reviewing", "review-requested:@me"),
            ("authored", "author:@me"),
            ("all", ""),
        ],
    ),
    (
        SourceList::PullRequests,
        "draft",
        &[("only", "draft:true"), ("hide", "draft:false"), ("all", "")],
    ),
    (
        SourceList::PullRequests,
        "review",
        &[
            ("approved", "review:approved"),
            ("changes-requested", "review:changes_requested"),
            ("review-required", "review:required"),
            ("none", "review:none"),
            ("all", ""),
        ],
    ),
    (
        SourceList::PullRequests,
        "checks",
        &[
            ("passing", "status:success"),
            ("failing", "status:failure"),
            ("all", ""),
        ],
    ),
    (
        SourceList::Issues,
        "state",
        &[("open", "is:open"), ("closed", "is:closed"), ("all", "")],
    ),
    (
        SourceList::Issues,
        "involvement",
        &[
            ("assigned", "assignee:@me"),
            ("authored", "author:@me"),
            ("mentioned", "mentions:@me"),
            ("all", ""),
        ],
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubView {
    pub url: String,
    pub partly: bool,
}

fn term(list: SourceList, filter: &SourceFilter) -> Option<String> {
    let (field, value) = (filter.field.as_str(), filter.value.as_str());
    let login = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    match (list, field, value) {
        (SourceList::Issues, "labels", _) if !value.is_empty() && !value.contains('"') => {
            Some(format!("label:\"{value}\""))
        }
        (SourceList::Issues, "assignee", "me") => Some("assignee:@me".into()),
        (SourceList::Issues, "assignee", _) if value.bytes().all(login) => {
            Some(format!("assignee:{value}"))
        }
        _ => TERMS
            .iter()
            .find(|(of, name, _)| *of == list && *name == field)
            .and_then(|(.., terms)| terms.iter().find(|(known, _)| *known == value))
            .map(|(_, term)| (*term).into()),
    }
}

pub fn github_view(
    repository: &Repository,
    list: SourceList,
    filters: &[SourceFilter],
) -> GithubView {
    let found: Vec<Option<String>> = filters.iter().map(|filter| term(list, filter)).collect();
    let partly = found.contains(&None);
    let Repository { owner, name } = repository;
    let base = format!("https://github.com/{owner}/{name}");
    let (page, kind) = match list {
        SourceList::PullRequests => ("pulls", "is:pr"),
        SourceList::Issues => ("issues", "is:issue"),
        SourceList::Branches => {
            let url = format!("{base}/branches");
            return GithubView { url, partly };
        }
    };
    let mut terms = vec![kind.to_owned()];
    if !filters.iter().any(|filter| filter.field == "state") {
        terms.push("is:open".to_owned());
    }
    terms.extend(found.into_iter().flatten().filter(|term| !term.is_empty()));
    let url = format!("{base}/{page}?q={}", query_value(&terms.join(" ")));
    GithubView { url, partly }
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
