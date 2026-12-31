use crate::chart_axis::{date_of, day_of};
use crate::database::valid_date;
use crate::markdown;
use crate::role::Scope;
use crate::store::Store;
use crate::workspace_markdown::PAGE_LINK;
use crate::{Error, PageId, Paragraph, Permission, TextMark, Workspace};
use pulldown_cmark::{Event, Parser, Tag};

const DATE_LINK: &str = "liquid://date/";

pub fn mention_days(query: &str, today: &str) -> Vec<(String, String)> {
    if !valid_date(today) {
        return Vec::new();
    }
    let now = day_of(today);
    let query = query.trim().to_ascii_lowercase();
    let mut days = Vec::new();
    let mut offer = |name: &str, delta| {
        let date = date_of(now + delta);
        if name.to_ascii_lowercase().starts_with(&query) && valid_date(&date) {
            days.push((name.to_owned(), date));
        }
    };
    offer("Today", 0);
    offer("Tomorrow", 1);
    if !query.is_empty() {
        let names = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split_whitespace();
        for (index, name) in (0_i64..).zip(names) {
            let ahead = (index - now - 4).rem_euclid(7) + 1;
            offer(&format!("Next {name}"), ahead);
        }
        let words = query.split_whitespace().collect::<Vec<_>>();
        if let ["in", number, _] = words.as_slice()
            && let Ok(n @ 1..=9999) = number.parse::<i64>()
        {
            for (name, factor) in [("day", 1), ("week", 7)] {
                offer(
                    &format!("In {n} {name}{}", if n == 1 { "" } else { "s" }),
                    n * factor,
                );
            }
        }
        if is_day(&query) {
            offer(&query, day_of(&query) - now);
        }
    }
    days
}

fn is_day(date: &str) -> bool {
    date.len() == 10 && valid_date(date)
}

pub(crate) fn page(target: &str) -> Option<PageId> {
    PageId::parse(target.strip_prefix("page:")?)
}

pub(crate) fn in_marks(marks: &[TextMark]) -> Option<(&str, &str)> {
    marks.iter().find_map(|m| match m {
        TextMark::Mention { target, shown } => Some((target.as_str(), shown.as_str())),
        _ => None,
    })
}

pub(crate) fn agent(target: &str) -> Option<(&str, &str)> {
    let path = target.strip_prefix("agent:")?;
    let (host, rest) = path.split_once('/')?;
    let (id, rest) = rest.split_once('/')?;
    let (key, name) = rest.split_once('/')?;
    let address = |s: &str| {
        !s.is_empty()
            && s.len() <= 200
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
    };
    let path = path.strip_suffix(rest)?.strip_suffix('/')?;
    (address(host)
        && address(id)
        && crate::ActionId::parse(key).is_some()
        && !name.trim().is_empty()
        && name.chars().count() <= 200
        && !name.contains(['@', '\n', '\r']))
    .then_some((path, name))
}

pub(crate) fn named(path: &str, name: &str) -> Option<String> {
    let target = format!("agent:{path}/{}/{name}", crate::id::fresh().ok()?);
    agent(&target)?;
    Some(target)
}

pub(crate) fn valid(target: &str) -> bool {
    agent(target).is_some()
        || page(target).is_some()
        || target.strip_prefix("date:").is_some_and(is_day)
}

pub(crate) fn target(mark: &TextMark) -> Option<String> {
    let TextMark::Link(url) = mark else {
        return None;
    };
    from_url(url)
}

pub(crate) fn from_url(url: &str) -> Option<String> {
    if let Some(path) = url.strip_prefix("liquid://agent/") {
        return (path.matches('/').count() == 1).then(|| format!("agent:{path}"));
    }
    let target = if let Some(id) = url.strip_prefix(PAGE_LINK) {
        format!("page:{id}")
    } else {
        format!("date:{}", url.strip_prefix(DATE_LINK)?)
    };
    valid(&target).then_some(target)
}

pub(crate) fn targets(text: &str) -> impl Iterator<Item = String> + '_ {
    Parser::new_ext(text, markdown::options()).filter_map(|event| match event {
        Event::Start(Tag::Link { dest_url, .. }) => from_url(&dest_url),
        _ => None,
    })
}

impl<S: Store> Workspace<S> {
    pub(crate) fn hide_mention(
        &mut self,
        by: &Permission,
        target: &str,
        hidden: &mut Vec<String>,
    ) -> Result<(), Error> {
        if let Some(id) = page(target)
            && !self.reads_scope(by, &Scope::Page(id))?
        {
            hidden.push(target.into());
        }
        Ok(())
    }

    pub(crate) fn mention_title(
        &mut self,
        target: &str,
        hidden: &[String],
    ) -> Result<Option<String>, Error> {
        if let Some(id) = page(target) {
            if hidden.iter().any(|name| name == target) || !self.page_lives(&id)? {
                return Ok(None);
            }
            let title = self.title_as_read(&id)?;
            return Ok(Some(if title.is_empty() {
                "Untitled".into()
            } else {
                title.replace(['\n', '\r'], " ")
            }));
        }
        if let Some((_, name)) = agent(target) {
            return Ok(Some(name.into()));
        }
        Ok(target.strip_prefix("date:").map(str::to_owned))
    }

    pub(crate) fn show_mentions(
        &mut self,
        paragraphs: &mut [Paragraph],
        hidden: &[String],
        instead: &str,
    ) -> Result<(), Error> {
        for paragraph in paragraphs {
            for (index, run) in paragraph.runs.iter_mut().enumerate() {
                let Some(TextMark::Mention { target, shown }) = run
                    .marks
                    .iter_mut()
                    .find(|m| matches!(m, TextMark::Mention { .. }))
                else {
                    continue;
                };
                let url = if let Some(title) = self.mention_title(target, hidden)? {
                    *shown = title;
                    agent(target).map_or_else(
                        || format!("liquid://{}", target.replacen(':', "/", 1)),
                        |(path, _)| format!("liquid://agent/{path}"),
                    )
                } else {
                    *shown = instead.into();
                    crate::value_link::opaque(&paragraph.id, index)
                };
                run.marks.retain(|mark| !matches!(mark, TextMark::Link(_)));
                run.marks.push(TextMark::Link(url));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_days_are_fixed_when_chosen() {
        for (query, day) in [
            ("next fri", "2027-01-01"),
            ("in 2 weeks", "2027-01-08"),
            ("tom", "2026-12-26"),
        ] {
            assert_eq!(mention_days(query, "2026-12-25")[0].1, day);
        }
        assert!(mention_days("2026-02-29", "2026-12-25").is_empty());
    }

    #[test]
    fn a_date_mention_names_a_day_without_a_time() {
        assert!(valid("date:2026-12-28"));
        assert!(!valid("date:2026-12-28T14:30[Europe/Vienna]"));
    }
}
