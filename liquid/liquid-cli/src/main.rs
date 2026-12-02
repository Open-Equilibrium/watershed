use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use liquid_channel::{
    CLIENT_WAIT, Failure, MAX_RESPONSE_BYTES, Request, Response, agent_reference, topic_reference,
};
use serde_json::{Value, json};

const USAGE: &str = "usage: liq status | pages | page read|new|import ... | tables | table read|rows ... | row add|set|rm ... | proposals | history [--mine] [--limit n] | apps | app new|read|draft|check|press|run ... | help workspace|tables|apps|--agent";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().map(String::as_str).eq(["help", "--agent"]) {
        print!("{}", agent_reference());
        std::process::exit(0);
    }
    if let [help, topic] = args.as_slice()
        && help == "help"
        && let Some(text) = topic_reference(topic)
    {
        print!("{text}");
        std::process::exit(0);
    }
    let response = match run(args) {
        Ok(response) => response,
        Err(failure) => Response::from(Err(failure)),
    };
    let code = if response.ok { 0 } else { 1 };
    let line = serde_json::to_string(&response).unwrap_or_else(|_| "{\"ok\":false}".into());
    println!("{line}");
    std::process::exit(code);
}

fn run(args: Vec<String>) -> Result<Response, Failure> {
    let thread = std::env::var("T3CODE_THREAD_ID")
        .ok()
        .filter(|thread| !thread.is_empty())
        .ok_or_else(|| {
            Failure::new(
                "no_thread",
                "liq runs inside a T3 Code agent thread; T3CODE_THREAD_ID is not set.",
            )
        })?;
    let (command, args) = parse(&args)?;
    let path = liquid_channel::socket_path().map_err(|error| Failure::new("failed", error))?;
    send(
        &path,
        &Request {
            thread,
            command,
            args,
        },
    )
}

#[derive(Default)]
struct Flags {
    positional: Vec<String>,
    values: BTreeMap<String, Vec<String>>,
    switches: Vec<String>,
}

fn flags(rest: &[String], valued: &[&str], switches: &[&str]) -> Result<Flags, Failure> {
    let mut parsed = Flags::default();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        if let Some(name) = word.strip_prefix("--") {
            if switches.contains(&name) {
                parsed.switches.push(name.to_owned());
            } else if valued.contains(&name) {
                let value = words
                    .next()
                    .ok_or_else(|| usage(&format!("--{name} takes a value")))?;
                parsed
                    .values
                    .entry(name.to_owned())
                    .or_default()
                    .push(value.clone());
            } else {
                return Err(usage(&format!("no option --{name}")));
            }
        } else {
            parsed.positional.push(word.clone());
        }
    }
    Ok(parsed)
}

impl Flags {
    fn one(&self, name: &str) -> Option<&str> {
        self.values
            .get(name)
            .and_then(|values| values.last())
            .map(String::as_str)
    }

    fn all(&self, name: &str) -> Vec<String> {
        self.values.get(name).cloned().unwrap_or_default()
    }

    fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|switch| switch == name)
    }

    fn count(&self, name: &str) -> Result<Option<u64>, Failure> {
        self.one(name)
            .map(|text| {
                text.parse()
                    .map_err(|_| usage(&format!("--{name} takes a whole number")))
            })
            .transpose()
    }
}

fn usage(text: &str) -> Failure {
    Failure::new("usage", format!("{text}. {USAGE}"))
}

fn parse(args: &[String]) -> Result<(String, Value), Failure> {
    let (head, rest) = args.split_first().ok_or_else(|| usage("no command"))?;
    let (command, args) = match head.as_str() {
        "status" => ("status", json!({})),
        "pages" => ("pages", json!({})),
        "tables" => ("tables", json!({})),
        "apps" => ("apps", json!({})),
        "proposals" => ("proposals", json!({})),
        "history" => {
            let flags = flags(rest, &["limit"], &["mine"])?;
            (
                "history",
                json!({"mine": flags.switch("mine"), "limit": flags.count("limit")?}),
            )
        }
        "page" => return parse_page(rest),
        "table" => return parse_table(rest),
        "row" => return parse_row(rest),
        "app" => return parse_app(rest),
        _ => return Err(usage(&format!("no command {head}"))),
    };
    Ok((command.to_owned(), args))
}

fn parse_page(rest: &[String]) -> Result<(String, Value), Failure> {
    let (action, rest) = rest
        .split_first()
        .ok_or_else(|| usage("page needs an action"))?;
    match action.as_str() {
        "read" => {
            let flags = flags(rest, &[], &[])?;
            let page = one_positional(&flags, "a Page")?;
            Ok(("page read".into(), json!({"page": page})))
        }
        "new" => {
            let flags = flags(rest, &["under"], &[])?;
            let title = one_positional(&flags, "a title")?;
            Ok((
                "page new".into(),
                json!({"title": title, "under": flags.one("under")}),
            ))
        }
        "import" => {
            let flags = flags(rest, &["under"], &[])?;
            if flags.positional.is_empty() {
                return Err(usage("page import needs a file or folder"));
            }
            let paths = flags
                .positional
                .iter()
                .map(|path| absolute(path))
                .collect::<Result<Vec<String>, Failure>>()?;
            Ok((
                "page import".into(),
                json!({"paths": paths, "under": flags.one("under")}),
            ))
        }
        _ => Err(usage(&format!("no page action {action}"))),
    }
}

fn parse_table(rest: &[String]) -> Result<(String, Value), Failure> {
    let (action, rest) = rest
        .split_first()
        .ok_or_else(|| usage("table needs an action"))?;
    if action == "read" {
        let table = one_positional(&flags(rest, &[], &[])?, "a Table")?;
        return Ok(("table read".into(), json!({"table": table})));
    }
    if action != "rows" {
        return Err(usage(&format!("no table action {action}")));
    }
    let flags = flags(rest, &["where", "sort", "limit", "cursor"], &[])?;
    let table = one_positional(&flags, "a Table")?;
    Ok((
        "table rows".into(),
        json!({
            "table": table,
            "where": flags.all("where"),
            "sort": flags.all("sort"),
            "limit": flags.count("limit")?,
            "cursor": flags.one("cursor"),
        }),
    ))
}

fn parse_row(rest: &[String]) -> Result<(String, Value), Failure> {
    let (action, rest) = rest
        .split_first()
        .ok_or_else(|| usage("row needs an action"))?;
    let flags = flags(rest, &["set"], &[])?;
    let table = flags
        .positional
        .first()
        .cloned()
        .ok_or_else(|| usage("row needs a Table"))?;
    let row = flags.positional.get(1).cloned();
    let set = flags.all("set");
    let (command, args) = match (action.as_str(), row) {
        ("add", None) => ("row add", json!({"table": table, "set": set})),
        ("set", Some(row)) => ("row set", json!({"table": table, "row": row, "set": set})),
        ("rm", Some(row)) => ("row rm", json!({"table": table, "row": row})),
        _ => return Err(usage(&format!("row {action} takes other arguments"))),
    };
    Ok((command.into(), args))
}

fn one_positional(flags: &Flags, noun: &str) -> Result<String, Failure> {
    match flags.positional.as_slice() {
        [only] => Ok(only.clone()),
        _ => Err(usage(&format!("expected {noun}"))),
    }
}

fn positionals<const N: usize>(flags: &Flags, expected: &str) -> Result<[String; N], Failure> {
    <[String; N]>::try_from(flags.positional.clone())
        .map_err(|_| usage(&format!("expected {expected}")))
}

fn parse_app(rest: &[String]) -> Result<(String, Value), Failure> {
    let (action, rest) = rest
        .split_first()
        .ok_or_else(|| usage("app needs an action"))?;
    match action.as_str() {
        "new" => {
            let [page, name] = positionals(&flags(rest, &[], &[])?, "a Page and a name")?;
            Ok(("app new".into(), json!({"page": page, "name": name})))
        }
        "read" => {
            let app = one_positional(&flags(rest, &[], &[])?, "an App")?;
            Ok(("app read".into(), json!({"app": app})))
        }
        "check" => {
            let flags = flags(rest, &[], &["done"])?;
            let app = one_positional(&flags, "an App")?;
            Ok((
                "app check".into(),
                json!({"app": app, "done": flags.switch("done")}),
            ))
        }
        "press" => {
            let flags = flags(rest, &["value"], &[])?;
            let [app, element] = positionals(&flags, "an App and #id")?;
            Ok((
                "app press".into(),
                json!({"app": app, "element": element, "value": flags.one("value")}),
            ))
        }
        "run" => {
            let flags = flags(rest, &["args"], &[])?;
            let [app, action] = positionals(&flags, "an App and an action")?;
            let args = match flags.one("args") {
                Some(text) => {
                    serde_json::from_str(text).map_err(|_| usage("--args takes a JSON object"))?
                }
                None => json!({}),
            };
            Ok((
                "app run".into(),
                json!({"app": app, "action": action, "args": args}),
            ))
        }
        "draft" => parse_app_draft(rest),
        _ => Err(usage(&format!("no app action {action}"))),
    }
}

fn parse_app_draft(rest: &[String]) -> Result<(String, Value), Failure> {
    let (action, rest) = rest
        .split_first()
        .ok_or_else(|| usage("app draft needs an action"))?;
    match action.as_str() {
        "write" => {
            let flags = flags(rest, &["file"], &[])?;
            let [app, path] = positionals(&flags, "an App and a file path")?;
            let text = match flags.one("file") {
                Some(file) => std::fs::read_to_string(file)
                    .map_err(|error| Failure::new("usage", format!("{file}: {error}")))?,
                None => {
                    let mut text = String::new();
                    std::io::stdin()
                        .read_to_string(&mut text)
                        .map_err(|error| Failure::new("usage", error.to_string()))?;
                    text
                }
            };
            Ok((
                "app draft write".into(),
                json!({"app": app, "path": path, "text": text}),
            ))
        }
        "rm" => {
            let [app, path] = positionals(&flags(rest, &[], &[])?, "an App and a file path")?;
            Ok(("app draft rm".into(), json!({"app": app, "path": path})))
        }
        "summary" => {
            let [app, summary] = positionals(&flags(rest, &[], &[])?, "an App and a line")?;
            Ok((
                "app draft summary".into(),
                json!({"app": app, "summary": summary}),
            ))
        }
        "connect" => {
            let [app, alias, table] =
                positionals(&flags(rest, &[], &[])?, "an App, an alias and a Table")?;
            Ok((
                "app draft connect".into(),
                json!({"app": app, "alias": alias, "table": table}),
            ))
        }
        "disconnect" => {
            let [app, alias] = positionals(&flags(rest, &[], &[])?, "an App and an alias")?;
            Ok((
                "app draft disconnect".into(),
                json!({"app": app, "alias": alias}),
            ))
        }
        _ => Err(usage(&format!("no app draft action {action}"))),
    }
}

fn absolute(path: &str) -> Result<String, Failure> {
    let real: PathBuf = std::fs::canonicalize(path)
        .map_err(|error| Failure::new("usage", format!("{path}: {error}")))?;
    real.to_str()
        .map(str::to_owned)
        .ok_or_else(|| Failure::new("usage", format!("{path} is not valid UTF-8")))
}

fn send(path: &Path, request: &Request) -> Result<Response, Failure> {
    let mut stream = UnixStream::connect(path).map_err(|_| {
        match std::fs::read_to_string(liquid_channel::off_path(path)) {
            Ok(reason) => Failure::new("channel_off", reason.trim()),
            Err(_) => Failure::new(
                "not_running",
                "Liquid is not running; open the Workspace in Liquid first.",
            ),
        }
    })?;
    stream
        .set_read_timeout(Some(CLIENT_WAIT))
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    let mut line =
        serde_json::to_vec(request).map_err(|error| Failure::new("failed", error.to_string()))?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    let mut answer = String::new();
    BufReader::new(Read::take(&stream, MAX_RESPONSE_BYTES as u64 + 1))
        .read_line(&mut answer)
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    serde_json::from_str(&answer).map_err(|_| Failure::new("failed", "Liquid's answer is no JSON."))
}
