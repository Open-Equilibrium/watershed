use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

use liquid_channel::{
    CLIENT_WAIT, COMMANDS, Failure, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Request, Response,
    TOPICS, agent_reference, topic_reference, usage_line,
};
use serde_json::{Value, json};

mod import;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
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

fn usage(text: &str) -> Failure {
    Failure::new("usage", format!("{text}. {}", usage_line()))
}

fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("failed", error.to_string())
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
    let path = liquid_channel::socket_path().map_err(failed)?;
    let sources = import::gather(&paths)?;
    send(&path, request, &sources)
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
            let value = rest
                .next()
                .ok_or_else(|| usage(&format!("--{flag} takes a value")))?;
            values.entry(flag).or_default().push(value);
        } else {
            return Err(usage(&format!("no option --{flag}")));
        }
    }
    let import = command.name == "page import";
    let count = command.fields.len();
    if fields.len() < count || (!import && fields.len() != count) {
        let expected = if import { "at least" } else { "exactly" };
        return Err(usage(&format!(
            "liq {} takes {expected} {count} argument(s)",
            command.name
        )));
    }
    if !import {
        for (key, value) in command.fields.iter().zip(&fields) {
            args[*key] = json!(value);
        }
    }
    for &flag in command.valued {
        let all = values.remove(flag).unwrap_or_default();
        let last = all.last().copied();
        args[flag] = match flag {
            "file" => {
                args["text"] = text_input(last)?.into();
                continue;
            }
            "set" | "where" | "sort" => json!(all),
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
    if command.name == "code set" {
        args["text"] = text_input(None)?.into();
    }
    let request = Request {
        thread,
        command: command.name.into(),
        args,
    };
    Ok((request, if import { fields } else { Vec::new() }))
}

fn send(path: &Path, request: Request, sources: &[import::Source]) -> Result<Response, Failure> {
    let mut line = serde_json::to_vec(&request).map_err(failed)?;
    if line.len() > MAX_REQUEST_BYTES {
        return Err(too_large());
    }
    line.push(b'\n');
    let stream = UnixStream::connect(path).map_err(|error| unreachable(path, &error))?;
    stream.set_read_timeout(Some(CLIENT_WAIT)).map_err(failed)?;
    stream
        .set_write_timeout(Some(CLIENT_WAIT))
        .map_err(failed)?;
    let mut reader = BufReader::new(&stream);
    (&stream).write_all(&line).map_err(failed)?;
    if !sources.is_empty() {
        match import::exchange(&stream, &mut reader, sources) {
            Ok(Some(reply)) => return Ok(reply),
            Ok(None) => (),
            Err(error) if error.code == "failed" => {
                return read_response(&mut reader).map_err(|_| error);
            }
            Err(error) => return Err(error),
        }
    }
    read_response(&mut reader)
}

fn too_large() -> Failure {
    Failure::limit(
        "too_large",
        format!("A request is at most {MAX_REQUEST_BYTES} bytes."),
        MAX_REQUEST_BYTES,
        None,
    )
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
        return Err(too_large());
    }
    String::from_utf8(bytes).map_err(|_| invalid(io::ErrorKind::InvalidData.into()))
}

fn answer(reader: &mut impl BufRead) -> Result<String, Failure> {
    let mut line = String::new();
    reader
        .take(MAX_RESPONSE_BYTES as u64 + 1)
        .read_line(&mut line)
        .map_err(failed)?;
    if line.len() > MAX_RESPONSE_BYTES {
        return Err(Failure::limit(
            "too_large",
            format!("An answer is at most {MAX_RESPONSE_BYTES} bytes."),
            MAX_RESPONSE_BYTES,
            None,
        ));
    }
    Ok(line)
}

fn read_response(reader: &mut impl BufRead) -> Result<Response, Failure> {
    serde_json::from_str(&answer(reader)?).map_err(|_| failed("Liquid's answer is no JSON."))
}

fn unreachable(path: &Path, error: &std::io::Error) -> Failure {
    if let Ok(reason) = std::fs::read_to_string(liquid_channel::off_path(path)) {
        return Failure::new("channel_off", reason.trim());
    }
    match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => Failure::new(
            "not_running",
            "Liquid is not running; open the Workspace in Liquid first.",
        ),
        std::io::ErrorKind::PermissionDenied => Failure::new(
            "permission_denied",
            format!("liq may not open Liquid's channel: {error}"),
        ),
        _ => Failure::new("failed", error.to_string()),
    }
}
