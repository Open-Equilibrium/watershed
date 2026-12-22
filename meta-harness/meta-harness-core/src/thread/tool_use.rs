use serde_json::Value;

use crate::event::{FileOperation, ToolAction, ToolUse};

const PATH_KEYS: [&str; 8] = [
    "path",
    "filePath",
    "file_path",
    "relativePath",
    "filename",
    "fileName",
    "newPath",
    "oldPath",
];
const NESTED_KEYS: [&str; 7] = [
    "locations",
    "item",
    "input",
    "result",
    "rawInput",
    "data",
    "changes",
];
const QUERY_KEYS: [&str; 6] = ["pattern", "query", "searchTerm", "regex", "grep", "needle"];
const GLOB_KEYS: [&str; 6] = [
    "glob",
    "globPattern",
    "glob_pattern",
    "include",
    "filePattern",
    "file_pattern",
];
const FOLDER_KEYS: [&str; 6] = [
    "path",
    "target_directory",
    "targetDirectory",
    "directory",
    "cwd",
    "root",
];
const SHELLS: [&str; 7] = ["sh", "bash", "zsh", "dash", "ash", "ksh", "fish"];
const WRAPPERS: [&str; 8] = [
    "sudo", "env", "command", "exec", "builtin", "nohup", "time", "noglob",
];
const MAX_READ_FILES: usize = 8;
const MAX_NESTING: usize = 4;

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn first<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| text(value, key))
}

pub(super) fn tool_use(item: &Value) -> ToolUse {
    let mut used = match item["type"].as_str().unwrap_or_default() {
        "command_execution" => ToolUse {
            action: ToolAction::Command,
            label: text(item, "description").map(str::to_owned),
            program: item["input"].as_str().and_then(program),
            ..ToolUse::default()
        },
        "file_change" => ToolUse {
            action: ToolAction::Edit,
            files: changed_files(item),
            operation: operation(item),
            ..ToolUse::default()
        },
        "file_search" => file_search(item),
        "web_search" => web_search(item),
        _ => dynamic(item),
    };
    let source = &item["toolSource"];
    used.source = text(source, "name").map(str::to_owned);
    used.integration = source["kind"] == "integration";
    used
}

fn changed_files(item: &Value) -> Vec<String> {
    let changes: Vec<_> = item["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|change| Some(change["path"].as_str()?.to_owned()))
        .collect();
    if changes.is_empty() {
        item["fileName"]
            .as_str()
            .map(str::to_owned)
            .into_iter()
            .collect()
    } else {
        changes
    }
}

fn operation(item: &Value) -> Option<FileOperation> {
    let changes = item["changes"].as_array().map_or(&[][..], Vec::as_slice);
    let (name, moved) = match changes {
        [] => (&item["operation"], false),
        [change] => (
            &change["operation"],
            text(change, "oldPath").is_some_and(|old| change["path"] != old),
        ),
        _ => return None,
    };
    match name.as_str()? {
        "add" | "create" => Some(FileOperation::Create),
        "modify" | "update" | "edit" if !moved => Some(FileOperation::Edit),
        _ => None,
    }
}

fn file_search(item: &Value) -> ToolUse {
    let title = text(item, "title");
    let pattern = text(item, "pattern");
    let by_name = title
        .zip(pattern)
        .and_then(|(title, pattern)| title.strip_prefix(&format!("Searched files {pattern}")))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(" in "));
    ToolUse {
        action: if by_name {
            ToolAction::FileSearch
        } else {
            ToolAction::CodeSearch
        },
        label: Some(title.map_or_else(
            || {
                pattern.map_or_else(
                    || "Searched files".to_owned(),
                    |pattern| format!("Searched {pattern}"),
                )
            },
            str::to_owned,
        )),
        ..ToolUse::default()
    }
}

fn web_search(item: &Value) -> ToolUse {
    let title = text(item, "title");
    let code = title.is_some_and(|title| {
        title
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|word| word.eq_ignore_ascii_case("grep"))
    });
    let patterns: Vec<_> = item["patterns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let label = if patterns.is_empty() {
        title.unwrap_or("Searched the web").to_owned()
    } else {
        patterns.join(", ")
    };
    ToolUse {
        action: if code {
            ToolAction::CodeSearch
        } else {
            ToolAction::WebSearch
        },
        label: Some(label),
        ..ToolUse::default()
    }
}

fn dynamic(item: &Value) -> ToolUse {
    let tool = text(item, "toolName");
    let input = &item["input"];
    let action = if text(item, "viewedImagePath").is_some() {
        ToolAction::Read
    } else {
        tool.map_or(ToolAction::Other, classify)
    };
    let title = || text(item, "title").or(tool).unwrap_or("Tool").to_owned();
    let mut used = ToolUse {
        action,
        tool: tool.map(str::to_owned),
        act: text(input, "action").map(str::to_owned),
        ..ToolUse::default()
    };
    match action {
        ToolAction::Read => {
            collect_paths(input, &mut used.files, 0);
            if used.files.is_empty() {
                used.files
                    .extend(text(item, "viewedImagePath").map(str::to_owned));
            }
        }
        ToolAction::CodeSearch => {
            used.label = Some(search_label(input).unwrap_or_else(title));
        }
        _ => used.label = Some(tool_title(tool, input, item).unwrap_or_else(title)),
    }
    used
}

fn classify(tool: &str) -> ToolAction {
    if tool.contains("__") || tool.contains(['.', '/']) {
        return ToolAction::Other;
    }
    let name: String = tool
        .chars()
        .filter(|c| !matches!(c, '_' | '-') && !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    match name.as_str() {
        "find" | "grep" | "glob" | "rg" | "ls" => ToolAction::CodeSearch,
        "terminal" | "bash" | "shell" => ToolAction::Command,
        "read" | "readfile" => ToolAction::Read,
        _ => ToolAction::Other,
    }
}

fn tool_title(tool: Option<&str>, input: &Value, item: &Value) -> Option<String> {
    let tool = tool?;
    if tool == "Skill" {
        return text(input, "skill").map(|skill| format!("Skill: {skill}"));
    }
    if !matches!(tool, "js" | "cua_repl.js" | "node_repl.js") {
        return None;
    }
    let given = text(input, "title").or_else(|| {
        text(item, "title")
            .filter(|t| !t.eq_ignore_ascii_case("js") && !t.eq_ignore_ascii_case(tool))
    });
    Some(given.map_or_else(
        || {
            if tool == "cua_repl.js" || item["toolSurface"] == "computer" {
                "Computer use".to_owned()
            } else {
                "Run JavaScript".to_owned()
            }
        },
        str::to_owned,
    ))
}

fn collect_paths(value: &Value, paths: &mut Vec<String>, depth: usize) {
    if depth > MAX_NESTING || paths.len() >= MAX_READ_FILES {
        return;
    }
    match value {
        Value::Array(entries) => {
            for entry in entries {
                collect_paths(entry, paths, depth + 1);
            }
        }
        Value::Object(fields) => {
            for path in PATH_KEYS.iter().filter_map(|key| text(value, key)) {
                if paths.len() < MAX_READ_FILES && paths.iter().all(|known| known != path) {
                    paths.push(path.to_owned());
                }
            }
            for nested in NESTED_KEYS.iter().filter_map(|key| fields.get(*key)) {
                collect_paths(nested, paths, depth + 1);
            }
        }
        _ => {}
    }
}

fn search_label(input: &Value) -> Option<String> {
    let folder = first(input, &FOLDER_KEYS).and_then(|folder| {
        folder
            .split(['/', '\\'])
            .rfind(|part| !part.is_empty() && *part != ".")
    });
    Some(
        match (first(input, &QUERY_KEYS), first(input, &GLOB_KEYS), folder) {
            (Some(query), _, Some(folder)) => format!("Searched {query} in {folder}"),
            (_, Some(glob), Some(folder)) => format!("Searched files {glob} in {folder}"),
            (_, Some(glob), None) => format!("Searched files {glob}"),
            (Some(query), None, None) => format!("Searched {query}"),
            (None, None, Some(folder)) => format!("Searched in {folder}"),
            (None, None, None) => return None,
        },
    )
}

fn base(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

pub(super) fn unwrapped(command: &str) -> &str {
    let command = command.trim();
    let mut rest = command;
    let mut words = 0;
    while let Some((word, after)) = rest.split_once(char::is_whitespace) {
        let after = after.trim_start();
        if words == 0 && !SHELLS.contains(&base(word)) {
            return command;
        }
        if words > 0 && word.starts_with('-') && !word.starts_with("--") && word.ends_with('c') {
            return quoted(after).unwrap_or(command);
        }
        if words > 0 && !word.starts_with('-') {
            return command;
        }
        words += 1;
        rest = after;
    }
    command
}

fn quoted(script: &str) -> Option<&str> {
    let quote = script.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let inner = script.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inner.contains(quote) && !inner.contains('\\')).then_some(inner)
}

fn program(command: &str) -> Option<String> {
    let mut script = unwrapped(command);
    while !script.is_empty() {
        let (segment, rest) = next_segment(script)?;
        if let Some(program) = segment_program(segment) {
            return Some(program);
        }
        script = rest;
    }
    None
}

fn next_segment(script: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    let mut chars = script.char_indices();
    while let Some((at, next)) = chars.next() {
        match (quote, next) {
            (Some(open), _) if next == open => quote = None,
            (Some('"' | '`') | None, '\\') => {
                chars.next();
            }
            (None, '\'' | '"' | '`') => quote = Some(next),
            (None, '#') if script[..at].ends_with(char::is_whitespace) || at == 0 => {
                let rest = script[at..].split_once('\n').map_or("", |(_, rest)| rest);
                return Some((&script[..at], rest));
            }
            (None, '\n' | ';') => return Some((&script[..at], &script[at + 1..])),
            (None, '&') if script[at..].starts_with("&&") => {
                return Some((&script[..at], &script[at + 2..]));
            }
            _ => {}
        }
    }
    quote.is_none().then_some((script, ""))
}

fn segment_program(segment: &str) -> Option<String> {
    let mut words = segment.split_whitespace().skip_while(|word| {
        WRAPPERS.contains(word)
            || word
                .split_once('=')
                .is_some_and(|(name, _)| name.chars().all(|c| c.is_alphanumeric() || c == '_'))
    });
    let word = base(words.next()?);
    let plain = word
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'));
    let setup = matches!(word, "cd" | "pushd" | "popd" | "set" | "export" | "source");
    (plain && !setup && !word.starts_with('-')).then(|| word.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_names_its_program_past_shells_folders_and_variables() {
        for (command, named) in [
            ("npm test", Some("npm")),
            ("/bin/zsh -lc 'cargo fmt --check'", Some("cargo")),
            ("cd liquid && RUST_LOG=debug /usr/bin/rg needle", Some("rg")),
            ("sudo systemctl restart", Some("systemctl")),
            ("cd liquid", None),
            ("$(pick) --now", None),
            ("cd 'a; rm b' && npm test", Some("npm")),
            (r#"export NOTE="a && rm \" b"; cargo test"#, Some("cargo")),
            (r"cd a\;b; ls", Some("ls")),
            ("# don't stop\ngit status", Some("git")),
            ("python - <<'E'\nprint(\"it's\")\nE", Some("python")),
            ("cd 'a; rm b", None),
            ("cd a # don't rebuild\ncargo test", Some("cargo")),
            ("cd a; # it's \"one\ncargo test", Some("cargo")),
            ("cd a#b && npm test", Some("npm")),
        ] {
            assert_eq!(program(command).as_deref(), named, "{command}");
        }
        assert_eq!(unwrapped("bash -lc \"ls -la\""), "ls -la");
        assert_eq!(unwrapped("bash build.sh -c x"), "bash build.sh -c x");
        assert_eq!(unwrapped("sh -c 'a' 'b'"), "sh -c 'a' 'b'");
    }
}
