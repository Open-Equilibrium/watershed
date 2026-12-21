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

pub(super) fn front_matter<'a>(skill_md: &'a str, key: &str) -> Option<&'a str> {
    let lines = skill_md.strip_prefix("---")?.lines().skip(1);
    lines
        .take_while(|line| line.trim_end() != "---")
        .filter_map(entry)
        .find_map(|(found, value)| (found == key).then_some(value))
}

fn by_name(skill_md: &str) -> bool {
    front_matter(skill_md, "disable-model-invocation").is_some_and(|value| {
        let value = value.split(" #").next().unwrap_or_default().trim();
        let value = value.trim_matches(['"', '\'']).to_ascii_lowercase();
        ["true", "yes", "on", "y", "1"].contains(&value.as_str())
    })
}

fn entry(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let (key, value) = line.split_once(':')?;
    Some((key.trim().trim_matches(['"', '\'']), value))
}

fn merged(text: &str) -> String {
    if text.trim_start().starts_with('{') {
        return in_json(text).unwrap_or_else(|| text.to_owned());
    }
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let policy = lines
        .iter()
        .position(|line| entry(line).is_some_and(|(key, _)| key == POLICY));
    match policy {
        None => lines.extend([format!("{POLICY}:"), format!("  {IMPLICIT}: false")]),
        Some(at) => {
            let (head, value) = lines[at].split_once(':').expect("an entry has a colon");
            match value.trim_start().strip_prefix('{') {
                Some(flow) => lines[at] = format!("{head}: {{{}", in_flow(flow)),
                None => {
                    if !value.trim_start().starts_with('#') {
                        lines[at] = format!("{head}:");
                    }
                    in_block(&mut lines, at + 1);
                }
            }
        }
    }
    lines.join("\n") + "\n"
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

fn in_flow(flow: &str) -> String {
    if let Some(at) = flow.find(IMPLICIT) {
        let (before, after) = flow.split_at(at + IMPLICIT.len());
        let end = after.find([',', '}']).unwrap_or(after.len());
        let quote = after.chars().next().filter(|c| ['"', '\''].contains(c));
        let quote = quote.map(String::from).unwrap_or_default();
        return format!("{before}{quote}: false{}", &after[end..]);
    }
    let more = if flow.trim_start().starts_with('}') {
        ""
    } else {
        ", "
    };
    format!("{IMPLICIT}: false{more}{}", flow.trim_start())
}

fn in_block(lines: &mut Vec<String>, first: usize) {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let blank = |line: &str| line.trim().is_empty() || line.trim_start().starts_with('#');
    let children = lines[first..]
        .iter()
        .take_while(|line| blank(line) || indent(line) > 0)
        .count();
    let block = first..first + children;
    let child = lines[block.clone()].iter().find(|line| !blank(line));
    let space = " ".repeat(child.map_or(2, |line| indent(line)));
    let line = format!("{space}{IMPLICIT}: false");
    let own = lines[block].iter().position(|line| {
        indent(line) == space.len()
            && entry(line.trim_start()).is_some_and(|(key, _)| key == IMPLICIT)
    });
    match own {
        Some(at) => lines[first + at] = line,
        None => lines.insert(first, line),
    }
}
