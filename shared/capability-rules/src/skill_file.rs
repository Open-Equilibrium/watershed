use std::borrow::Cow;

const NAME: &str = "name";
const DESCRIPTION: &str = "description";
const BY_NAME: &str = "disable-model-invocation";

pub struct SkillMd {
    pub name: Option<String>,
    pub description: String,
    pub front_matter: String,
    pub body: String,
}

pub fn parse(text: &str) -> SkillMd {
    let text = &text.replace("\r\n", "\n");
    let Some((block, body)) = split(text) else {
        return SkillMd {
            name: None,
            description: String::new(),
            front_matter: String::new(),
            body: text.to_string(),
        };
    };
    let found = entries(block);
    let held = |wanted| found.iter().find(|(key, _)| *key == wanted);
    let name = held(NAME).map(|(_, raw)| match value(raw) {
        block if block.starts_with(['|', '>']) => block.to_owned(),
        _ => scalar(raw),
    });
    let description = held(DESCRIPTION).map(|(_, raw)| scalar(raw));
    let front_matter = found
        .iter()
        .filter(|(key, _)| *key != NAME)
        .map(|(_, raw)| *raw)
        .collect();
    SkillMd {
        name: name.filter(|name| !name.is_empty()),
        description: description.unwrap_or_default(),
        front_matter,
        body: body.to_string(),
    }
}

pub fn render(name: &str, description: &str, front_matter: &str, body: &str) -> String {
    let found = entries(front_matter);
    let kept = found
        .iter()
        .find(|(key, raw)| *key == DESCRIPTION && scalar(raw) == description)
        .map(|(_, raw)| *raw);
    let mut head = format!("---\nname: {name}\n");
    match kept {
        Some(raw) => head.push_str(&spaced(raw)),
        None => head.push_str(&format!("{DESCRIPTION}: {}\n", yaml(description))),
    }
    for (key, raw) in &found {
        if *key != DESCRIPTION {
            head.push_str(&spaced(raw));
        }
    }
    head.push_str("---\n");
    if body.is_empty() {
        head
    } else {
        format!("{head}\n{body}")
    }
}

pub fn by_name(front_matter: &str) -> bool {
    let entries = entries(front_matter);
    let mut held = entries.iter().filter(|(key, _)| *key == BY_NAME);
    let on = ["true", "yes", "on", "y", "1"];
    held.next()
        .is_some_and(|(_, raw)| on.contains(&scalar(raw).to_ascii_lowercase().as_str()))
}

pub fn with_by_name(front_matter: &str, on: bool) -> String {
    if by_name(front_matter) == on {
        return front_matter.to_owned();
    }
    let others = entries(front_matter)
        .into_iter()
        .filter(|(key, _)| *key != BY_NAME);
    let mut text: String = others.map(|(_, raw)| raw).collect();
    if on {
        text.push_str(&format!("{BY_NAME}: true\n"));
    }
    text
}

fn split(text: &str) -> Option<(&str, &str)> {
    let (first, rest) = text.split_once('\n')?;
    if first.trim_end() != "---" {
        return None;
    }
    let mut end = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let body = &rest[end + line.len()..];
            return Some((&rest[..end], body.strip_prefix('\n').unwrap_or(body)));
        }
        end += line.len();
    }
    None
}

fn entries(block: &str) -> Vec<(&str, &str)> {
    let mut starts: Vec<(&str, usize)> = Vec::new();
    let mut at = 0;
    for line in block.split_inclusive('\n') {
        match key_of(line) {
            Some(key) => starts.push((key, at)),
            None if starts.is_empty() || line.starts_with('#') => starts.push(("", at)),
            None => {}
        }
        at += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, &(key, start))| {
            let end = starts.get(i + 1).map_or(block.len(), |next| next.1);
            (key, &block[start..end])
        })
        .collect()
}

fn key_of(line: &str) -> Option<&str> {
    if line.starts_with(|c: char| c.is_whitespace() || c == '#' || c == '-') {
        return None;
    }
    let (key, rest) = line.split_once(':')?;
    let key = key.trim_end().trim_matches(['"', '\'']);
    let known = [NAME, DESCRIPTION, BY_NAME].contains(&key);
    (known || !key.is_empty() && rest.starts_with(char::is_whitespace)).then_some(key)
}

fn value(raw: &str) -> &str {
    let head = raw.lines().next().unwrap_or_default();
    head.split_once(':').map_or("", |(_, value)| value).trim()
}

fn spaced(raw: &str) -> Cow<'_, str> {
    match raw.split_once(':') {
        Some((key, value)) if key_of(raw).is_some() && !value.starts_with(char::is_whitespace) => {
            format!("{key}: {value}").into()
        }
        _ => raw.into(),
    }
}

fn scalar(raw: &str) -> String {
    let value = value(raw);
    let more: Vec<&str> = raw
        .lines()
        .skip(1)
        .filter(|line| line.starts_with(char::is_whitespace))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if value.starts_with(['|', '>']) {
        return more.join(" ");
    }
    let joined = std::iter::once(value)
        .chain(more)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if joined.starts_with(['"', '\'']) {
        unquote(quoted(&joined))
    } else {
        without_comment(&joined)
    }
}

fn quoted(text: &str) -> &str {
    let quote = &text[..1];
    let escape = if quote == "\"" { '\\' } else { '\'' };
    let end = text.match_indices(quote).skip(1).find(|(at, _)| {
        let rest = &text[at + 1..];
        let ends = rest.trim().is_empty()
            || rest.trim_start_matches(' ').len() < rest.len()
                && rest.trim_start().starts_with('#');
        let inner = &text[1..*at];
        ends && (inner.len() - inner.trim_end_matches(escape).len()).is_multiple_of(2)
    });
    end.map_or(text, |(at, _)| &text[..=at])
}

fn without_comment(text: &str) -> String {
    let cut = text
        .match_indices('#')
        .map(|(at, _)| at)
        .find(|&at| at == 0 || text.as_bytes()[at - 1] == b' ')
        .unwrap_or(text.len());
    text[..cut].trim_end().to_string()
}

fn unquote(text: &str) -> String {
    if text.starts_with('"') {
        return serde_json::from_str(text).unwrap_or_else(|_| text.trim_matches('"').to_string());
    }
    match text
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
    {
        Some(inner) => inner.replace("''", "'"),
        None => text.to_string(),
    }
}

fn yaml(text: &str) -> String {
    let special = ["true", "false", "null", "~", "yes", "no", "on", "off"];
    let plain = !text.is_empty()
        && text.trim() == text
        && !text.starts_with(|c: char| "-?:,[]{}#&*!|>'\"%@`".contains(c))
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.contains(char::is_control)
        && !text.ends_with(':')
        && !special.contains(&text.to_ascii_lowercase().as_str())
        && text.parse::<f64>().is_err();
    if plain {
        text.to_string()
    } else {
        serde_json::to_string(text).unwrap_or_default()
    }
}
