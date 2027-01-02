use std::collections::BTreeMap;

const FOLDER: &str = "agents";
const FILE: &str = "agents/openai.yaml";
const POLICY: &str = "policy";
const IMPLICIT: &str = "allow_implicit_invocation";

pub(super) fn codex_file(files: &BTreeMap<String, String>) -> Option<(&str, String)> {
    let named = |name: &str| files.keys().find(|path| path.eq_ignore_ascii_case(name));
    if !by_name(files.get("SKILL.md")?) || named(FOLDER).is_some() {
        return None;
    }
    let Some(path) = named(FILE) else {
        return Some((FILE, merged("")));
    };
    Some((path, merged(&files[path])))
}

fn lines(skill_md: &str) -> impl Iterator<Item = &str> {
    skill_md
        .strip_prefix("---")
        .unwrap_or_default()
        .lines()
        .skip(1)
        .take_while(|line| line.trim_end() != "---")
}

pub(super) fn front_matter<'a>(skill_md: &'a str, key: &str) -> Option<&'a str> {
    lines(skill_md)
        .filter_map(entry)
        .find_map(|(found, value)| (found == key).then_some(value))
}

fn by_name(skill_md: &str) -> bool {
    let lines: Vec<&str> = lines(skill_md).collect();
    lines.iter().enumerate().any(|(at, line)| {
        entry(line).is_some_and(|(key, value)| {
            let more = lines[at + 1..].iter().copied();
            key == "disable-model-invocation"
                && !clearly_false(
                    value,
                    more.take_while(|line| {
                        line.trim().is_empty() || line.starts_with(char::is_whitespace)
                    }),
                )
        })
    })
}

fn clearly_false<'a>(value: &'a str, more: impl Iterator<Item = &'a str>) -> bool {
    let plain = without_comment(value);
    let text = if [">", ">-", ">+", "|", "|-", "|+"].contains(&plain) {
        joined(more.map(str::trim))
    } else {
        joined(std::iter::once(plain).chain(more.map(without_comment)))
    };
    let value = ['"', '\'']
        .into_iter()
        .find_map(|quote| text.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(&text);
    ["false", "no", "off", "n", "0"]
        .iter()
        .any(|word| value.eq_ignore_ascii_case(word))
}

fn joined<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(" ")
}

fn without_comment(text: &str) -> &str {
    let mut before = ' ';
    let comment = text.char_indices().find(|&(_, found)| {
        let starts = found == '#' && before.is_whitespace();
        before = found;
        starts
    });
    text[..comment.map_or(text.len(), |(at, _)| at)].trim()
}

fn entry(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let (key, value) = line.split_once(':')?;
    Some((key.trim().trim_matches(['"', '\'']), value))
}

fn merged(text: &str) -> String {
    let generated = [format!("{POLICY}:"), format!("  {IMPLICIT}: false")];
    if text.trim_start().starts_with('{') {
        return in_json(text).unwrap_or_else(|| generated.join("\n") + "\n");
    }
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let policy = lines
        .iter()
        .position(|line| entry(line).is_some_and(|(key, _)| key == POLICY));
    match policy {
        None => lines.extend(generated),
        Some(at) => {
            let more = lines[at + 1..].iter();
            let end = at + 1 + more.take_while(|line| entry(line).is_none()).count();
            if is_block(&lines[at..end]) {
                in_block(&mut lines, at + 1);
            } else {
                lines.splice(at..end, generated);
            }
        }
    }
    lines.join("\n") + "\n"
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty() || line.trim_start().starts_with('#')
}

fn is_block(policy: &[String]) -> bool {
    let value = entry(&policy[0]).map_or("", |(_, value)| value);
    let first = policy[1..].iter().find(|line| !is_blank(line));
    let is_plain = |line: &String| {
        let line = line.trim_start();
        line.starts_with(|c: char| c.is_ascii_alphabetic() || c == '"' || c == '\'')
            && entry(line).is_some()
    };
    is_blank(value) && first.is_none_or(is_plain)
}

fn in_json(text: &str) -> Option<String> {
    let mut document: serde_json::Value = serde_json::from_str(text).ok()?;
    let policy = &mut document[POLICY];
    if !policy.is_object() {
        *policy = serde_json::json!({});
    }
    policy[IMPLICIT] = false.into();
    serde_json::to_string_pretty(&document).ok()
}

fn in_block(lines: &mut Vec<String>, first: usize) {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let children = lines[first..]
        .iter()
        .take_while(|line| is_blank(line) || indent(line) > 0)
        .count();
    let block = first..first + children;
    let child = lines[block.clone()].iter().find(|line| !is_blank(line));
    let space = " ".repeat(child.map_or(2, |line| indent(line)));
    let line = format!("{space}{IMPLICIT}: false");
    let own = lines[block].iter().position(|line| {
        indent(line) == space.len()
            && entry(line.trim_start()).is_some_and(|(key, _)| key == IMPLICIT)
    });
    match own {
        Some(at) => {
            let at = first + at;
            let rest = lines[at + 1..].iter();
            let more = rest.take_while(|line| indent(line) > space.len() && !is_blank(line));
            let end = at + 1 + more.count();
            lines.splice(at..end, [line]);
        }
        None => lines.insert(first, line),
    }
}
