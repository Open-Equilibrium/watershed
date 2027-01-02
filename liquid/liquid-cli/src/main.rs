use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};

use liquid_channel::{
    COMMANDS, Failure, MAX_REQUEST_BYTES, Request, Response, TOPICS, agent_reference, is_asset,
    topic_reference,
};
use serde_json::{Value, json};

mod asset;
mod import;
mod local;
mod picture;
mod protocol;
mod relayed;
mod table;
mod wait;
use protocol::{Connection, too_large, usage};

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [path @ .., flag] = args.as_slice()
        && flag == "--help"
    {
        if path.is_empty() {
            println!("{}", liquid_channel::usage_line());
            return;
        }
        let name = path.join(" ");
        if let Some(command) = COMMANDS.iter().find(|command| command.name == name) {
            println!("{}", command.usage);
            return;
        }
    }
    let result = if args.first().is_some_and(|word| word == "help") {
        let text = match &args[1..] {
            [flag] if flag == "--agent" => Some(agent_reference()),
            [topic] => topic_reference(topic),
            _ => None,
        };
        if let Some(text) = text {
            print!("{text}");
            return;
        }
        Err(usage(&format!(
            "help takes one of: {}, --agent",
            TOPICS.join(", ")
        )))
    } else {
        run(&args)
    };
    let response = result.unwrap_or_else(|error| Response::from(Err(error)));
    let line = serde_json::to_string(&response).expect("JSON response");
    println!("{line}");
    std::process::exit(i32::from(!response.ok));
}

fn run(words: &[String]) -> Result<Response, Failure> {
    let thread = std::env::var("T3CODE_THREAD_ID")
        .ok()
        .filter(|thread| !thread.is_empty())
        .ok_or_else(|| {
            Failure::new(
                "no_thread",
                "liq runs inside a T3 Code agent thread; T3CODE_THREAD_ID is not set.",
            )
        })?;
    let (request, paths) = parse(words, thread)?;
    wait::answered(request, wait::longest(), |request| attempt(request, &paths))
}

fn attempt(mut request: Request, paths: &[&str]) -> Result<Response, Failure> {
    let (mut saved, mut given, mut drawn, mut written) = (None, Vec::new(), None, None);
    match request.command.as_str() {
        "app render" => {
            drawn = Some(picture::target(&mut request.args)?);
            given = picture::given(&mut request.args)?;
        }
        command if sends_asset(command, &request.args) => {
            given.push(asset::given(&mut request.args)?);
        }
        "table import" => given = table::given(&mut request.args)?,
        "table export" => written = Some(table::target(&mut request.args)?),
        "app read" => saved = asset::target(&mut request.args)?,
        _ => {}
    }
    if let Some(file) = saved {
        let ask = |asked| protocol::send(asked)?.response();
        return asset::save(ask, &request, &file);
    }
    let sources = import::gather(paths)?;
    let mut connection = protocol::send(request)?;
    if let Err(error) = picture::send(&mut connection.writer, given) {
        return Err(connection
            .response()
            .ok()
            .and_then(|refused| refused.error)
            .unwrap_or(error));
    }
    if let Some(file) = drawn {
        return picture::keep(connection.response()?, &file);
    }
    if let Some(file) = written {
        return table::keep(connection.response()?, &file);
    }
    if sources.is_empty() {
        return connection.response();
    }
    imported(&mut connection, &sources)
}

fn imported(connection: &mut Connection, sources: &[import::Source]) -> Result<Response, Failure> {
    match import::exchange(connection, sources) {
        Ok(Some(reply)) => Ok(reply),
        Ok(None) => connection.response(),
        Err(error) if error.code == "failed" && !connection.unheard => {
            connection.response().map_err(|_| error)
        }
        Err(error) => Err(error),
    }
}

fn sends_asset(command: &str, args: &Value) -> bool {
    command == "app draft write" && args["path"].as_str().is_some_and(is_asset)
}

fn parse(words: &[String], thread: String) -> Result<(Request, Vec<&str>), Failure> {
    let command = COMMANDS
        .iter()
        .find(|cmd| {
            let mut args = words.iter();
            cmd.name
                .split(' ')
                .all(|name| args.next().is_some_and(|word| word == name))
        })
        .ok_or_else(|| usage(&format!("no command {}", words.join(" "))))?;
    let mut rest = words.iter().skip(command.name.split(' ').count());
    let mut fields = Vec::new();
    let mut values: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut args = json!({});
    for flag in command.switches {
        args[*flag] = false.into();
    }
    while let Some(word) = rest.next() {
        let Some(flag) = word.strip_prefix("--") else {
            fields.push(word.as_str());
            continue;
        };
        if command.switches.contains(&flag) {
            args[flag] = true.into();
        } else if command.valued.contains(&flag) {
            let option = |word: &&String| {
                let named = word.strip_prefix("--");
                named.is_some_and(|name| {
                    command.valued.contains(&name) || command.switches.contains(&name)
                })
            };
            let value = rest
                .next()
                .filter(|word| !option(word))
                .ok_or_else(|| usage(&format!("--{flag} takes a value")))?;
            values.entry(flag).or_default().push(value);
        } else {
            return Err(usage(&format!("no option --{flag}")));
        }
    }
    let import = command.name == "page import";
    let count = command.fields.len();
    let open = import || command.many.is_some();
    if fields.len() < count || (!open && fields.len() != count) {
        let expected = if open { "at least" } else { "exactly" };
        return Err(usage(&format!(
            "liq {} takes {expected} {count} argument(s)",
            command.name
        )));
    }
    if !import {
        for (key, value) in command.fields.iter().zip(&fields) {
            args[*key] = json!(value);
        }
        if let Some(key) = command.many {
            args[key] = json!(fields[count..]);
        }
    }
    for &flag in command.valued {
        let all = values.remove(flag).unwrap_or_default();
        let last = all.last().copied();
        args[flag] = match flag {
            "file" if sends_asset(command.name, &args) => json!(last),
            "file" if last.is_none() && command.name != "app draft write" => {
                args["text"] = Value::Null;
                continue;
            }
            "file" => {
                args["text"] = text_input(last)?.into();
                continue;
            }
            "set" | "add" | "remove" | "where" | "sort" | "field" | "total" | "do" | "map"
            | "leave-out" | "option" | "clear" | "prefer" => json!(all),
            "row" | "page" if command.name == "row move" => json!(all),
            "limit" => json!(
                last.map(str::parse::<u64>)
                    .transpose()
                    .map_err(|_| usage("--limit takes a whole number"))?
            ),
            "args" => serde_json::from_str::<Value>(last.unwrap_or("{}"))
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| usage("--args takes a JSON object"))?,
            _ => json!(last),
        };
    }
    if matches!(
        command.name,
        "automation set" | "code set" | "page edit" | "table new" | "routine add"
    ) {
        args["text"] = text_input(None)?.into();
    }
    let request = Request {
        thread,
        command: command.name.into(),
        args,
        waits: None,
    };
    Ok((request, if import { fields } else { Vec::new() }))
}

fn text_input(file: Option<&str>) -> Result<String, Failure> {
    let invalid = |error: io::Error| {
        let path = file.map_or(String::new(), |p| format!("{p}: "));
        Failure::new("usage", format!("{path}{error}"))
    };
    let input: Box<dyn Read> = match file {
        Some(path) => Box::new(File::open(path).map_err(invalid)?),
        None => Box::new(io::stdin()),
    };
    let mut bytes = Vec::new();
    input
        .take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(too_large("A request", MAX_REQUEST_BYTES));
    }
    String::from_utf8(bytes).map_err(|_| invalid(io::ErrorKind::InvalidData.into()))
}
