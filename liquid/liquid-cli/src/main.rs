use std::collections::BTreeMap;
use std::fs::DirEntry;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use liquid_channel::{
    CLIENT_WAIT, COMMANDS, Command, Failure, MAX_IMPORT_FILES, MAX_IMPORT_TEXT, MAX_REQUEST_BYTES,
    MAX_RESPONSE_BYTES, Operands, Request, Response, TOPICS, agent_reference, topic_reference,
    usage_line,
};
use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|word| word == "help") {
        match help(&args[1..]) {
            Ok(text) => {
                print!("{text}");
                std::process::exit(0);
            }
            Err(failure) => finish(Response::from(Err(failure))),
        }
    }
    let response = match run(args) {
        Ok(response) => response,
        Err(failure) => Response::from(Err(failure)),
    };
    finish(response);
}

fn finish(response: Response) -> ! {
    let code = if response.ok { 0 } else { 1 };
    let line = serde_json::to_string(&response).unwrap_or_else(|_| "{\"ok\":false}".into());
    println!("{line}");
    std::process::exit(code);
}

fn help(rest: &[String]) -> Result<String, Failure> {
    match rest {
        [flag] if flag == "--agent" => Ok(agent_reference()),
        [topic] => topic_reference(topic).ok_or_else(|| {
            usage(&format!(
                "help takes one of: {}, --agent",
                TOPICS.join(", ")
            ))
        }),
        _ => Err(usage(&format!(
            "help takes one of: {}, --agent",
            TOPICS.join(", ")
        ))),
    }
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
    let request = Request {
        thread,
        command,
        args,
    };
    if request.command == "page import" {
        return import(&path, request.thread, &request.args);
    }
    send(&path, &request)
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
    Failure::new("usage", format!("{text}. {}", usage_line()))
}

fn command_of(words: &[String]) -> Result<&'static Command, Failure> {
    COMMANDS
        .iter()
        .filter(|command| {
            let name: Vec<&str> = command.name.split(' ').collect();
            words.len() >= name.len()
                && words
                    .iter()
                    .zip(&name)
                    .all(|(word, name)| word.as_str() == *name)
        })
        .max_by_key(|command| command.name.split(' ').count())
        .ok_or_else(|| usage(&format!("no command {}", words.join(" "))))
}

fn parse(words: &[String]) -> Result<(String, Value), Failure> {
    let command = command_of(words)?;
    let rest = words
        .get(command.name.split(' ').count()..)
        .unwrap_or_default();
    let flags = flags(rest, command.valued, command.switches)?;
    let (count, expected) = match command.operands {
        Operands::Exactly(count) => (count, "exactly"),
        Operands::AtLeast(count) => (count, "at least"),
    };
    let counted = match command.operands {
        Operands::Exactly(_) => flags.positional.len() == count,
        Operands::AtLeast(_) => flags.positional.len() >= count,
    };
    if !counted {
        return Err(usage(&format!(
            "liq {} takes {expected} {count} argument(s)",
            command.name
        )));
    }
    Ok((command.name.to_owned(), arguments(command.name, &flags)?))
}

fn arguments(name: &str, flags: &Flags) -> Result<Value, Failure> {
    let operand = |index: usize| flags.positional.get(index).cloned().unwrap_or_default();
    Ok(match name {
        "status" | "pages" | "tables" | "sources" | "apps" | "proposals" => json!({}),
        "history" => json!({"mine": flags.switch("mine"), "limit": flags.count("limit")?}),
        "page read" => json!({"page": operand(0)}),
        "page new" => json!({"title": operand(0), "under": flags.one("under")}),
        "page import" => json!({"paths": flags.positional, "under": flags.one("under")}),
        "code read" => json!({"code": operand(0)}),
        "code set" => json!({"code": operand(0), "text": text_input(flags)?}),
        "table read" => json!({"table": operand(0)}),
        "table rows" => json!({
            "table": operand(0),
            "where": flags.all("where"),
            "sort": flags.all("sort"),
            "limit": flags.count("limit")?,
            "cursor": flags.one("cursor"),
        }),
        "row add" => json!({"table": operand(0), "set": flags.all("set")}),
        "row set" => json!({"table": operand(0), "row": operand(1), "set": flags.all("set")}),
        "row rm" => json!({"table": operand(0), "row": operand(1)}),
        "app new" => json!({"page": operand(0), "name": operand(1)}),
        "app read" => json!({"app": operand(0)}),
        "app check" => json!({"app": operand(0), "done": flags.switch("done")}),
        "app press" => {
            json!({"app": operand(0), "element": operand(1), "value": flags.one("value")})
        }
        "app run" => {
            json!({"app": operand(0), "action": operand(1), "args": arguments_object(flags)?})
        }
        "app draft write" => {
            json!({"app": operand(0), "path": operand(1), "text": text_input(flags)?})
        }
        "app draft rm" => json!({"app": operand(0), "path": operand(1)}),
        "app draft summary" => json!({"app": operand(0), "summary": operand(1)}),
        "app draft connect" => json!({"app": operand(0), "alias": operand(1), "table": operand(2)}),
        "app draft disconnect" => json!({"app": operand(0), "alias": operand(1)}),
        _ => {
            return Err(Failure::new(
                "failed",
                format!("liq has no argument rule for {name}"),
            ));
        }
    })
}

fn arguments_object(flags: &Flags) -> Result<Value, Failure> {
    match flags.one("args") {
        None => Ok(json!({})),
        Some(text) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| usage("--args takes a JSON object")),
    }
}

fn text_input(flags: &Flags) -> Result<String, Failure> {
    match flags.one("file") {
        Some(file) => std::fs::read_to_string(file)
            .map_err(|error| Failure::new("usage", format!("{file}: {error}"))),
        None => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|error| Failure::new("usage", error.to_string()))?;
            Ok(text)
        }
    }
}

fn send(path: &Path, request: &Request) -> Result<Response, Failure> {
    let mut stream = UnixStream::connect(path).map_err(|error| unreachable(path, &error))?;
    stream
        .set_read_timeout(Some(CLIENT_WAIT))
        .and_then(|()| stream.set_write_timeout(Some(CLIENT_WAIT)))
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    let mut line =
        serde_json::to_vec(request).map_err(|error| Failure::new("failed", error.to_string()))?;
    if line.len() > MAX_REQUEST_BYTES {
        return Err(Failure::limit(
            "too_large",
            format!("A request is at most {MAX_REQUEST_BYTES} bytes."),
            MAX_REQUEST_BYTES,
            None,
        ));
    }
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

struct Source {
    path: String,
    disk: PathBuf,
    bytes: u64,
    base: PathBuf,
    root: PathBuf,
}

fn import(path: &Path, thread: String, args: &Value) -> Result<Response, Failure> {
    let paths: Vec<String> = args["paths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|path| path.as_str().map(str::to_owned))
        .collect();
    let sources = gather(&paths)?;
    let request = Request {
        thread,
        command: "page import".into(),
        args: json!({"under": args["under"]}),
    };
    let stream = connect(path)?;
    let mut writer = stream
        .try_clone()
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    let mut reader = BufReader::new(stream);
    match exchange_import(&mut writer, &mut reader, &request, &sources) {
        Ok(response) => Ok(response),
        Err(error) => read_response(&mut reader).map_err(|_| error),
    }
}

fn gather(paths: &[String]) -> Result<Vec<Source>, Failure> {
    let mut sources = Vec::new();
    for given in paths {
        let real = PathBuf::from(given)
            .canonicalize()
            .map_err(|error| usage(&format!("{given}: {error}")))?;
        let name = file_name(&real)?;
        let base = real
            .parent()
            .map_or_else(|| real.clone(), Path::to_path_buf);
        if real.is_dir() {
            walk(&real, &name, &base, &real, &mut sources)?;
        } else if real.is_file() {
            if is_markdown(&real) {
                let bytes = size_of(&real)?;
                push(
                    &mut sources,
                    Source {
                        path: name,
                        disk: real.clone(),
                        bytes,
                        base: base.clone(),
                        root: base,
                    },
                )?;
            }
        } else {
            return Err(usage(&format!("{given} is not a regular file")));
        }
    }
    if sources.is_empty() {
        return Err(usage("Liquid found no Markdown file there"));
    }
    let text: u64 = sources.iter().map(|source| source.bytes).sum();
    if text > MAX_IMPORT_TEXT {
        return Err(limit_failure(
            "Liquid imports at most the Markdown of MAX_IMPORT_TEXT bytes at once",
            MAX_IMPORT_TEXT as usize,
        ));
    }
    Ok(sources)
}

fn walk(
    dir: &Path,
    path: &str,
    base: &Path,
    root: &Path,
    sources: &mut Vec<Source>,
) -> Result<(), Failure> {
    let failed = |error: std::io::Error| usage(&format!("{}: {error}", dir.display()));
    let mut entries: Vec<DirEntry> = std::fs::read_dir(dir)
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    entries.sort_by_key(DirEntry::file_name);
    for entry in entries {
        let name = file_name(&entry.path())?;
        if name.starts_with('.') {
            continue;
        }
        let disk = entry.path();
        let kind = entry.file_type().map_err(failed)?;
        let inner = format!("{path}/{name}");
        if kind.is_dir() {
            walk(&disk, &inner, base, root, sources)?;
        } else if kind.is_file() && is_markdown(&disk) {
            let bytes = size_of(&disk)?;
            push(
                sources,
                Source {
                    path: inner,
                    disk,
                    bytes,
                    base: base.to_path_buf(),
                    root: root.to_path_buf(),
                },
            )?;
        } else if !kind.is_symlink() && is_markdown(&disk) {
            return Err(usage(&format!("{} is not a regular file", disk.display())));
        }
    }
    Ok(())
}

fn push(sources: &mut Vec<Source>, source: Source) -> Result<(), Failure> {
    if sources.len() >= MAX_IMPORT_FILES {
        return Err(limit_failure(
            "Liquid imports at most MAX_IMPORT_FILES Markdown files at once",
            MAX_IMPORT_FILES,
        ));
    }
    sources.push(source);
    Ok(())
}

fn limit_failure(text: &str, limit: usize) -> Failure {
    Failure::limit(
        "limit",
        format!("{text}: {limit}."),
        limit,
        Some("page import"),
    )
}

fn file_name(path: &Path) -> Result<String, Failure> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| usage(&format!("{} has no usable name", path.display())))
}

fn size_of(path: &Path) -> Result<u64, Failure> {
    std::fs::metadata(path)
        .map(|meta| meta.len())
        .map_err(|error| usage(&format!("{}: {error}", path.display())))
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

fn is_image(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            [
                "png", "jpg", "jpeg", "gif", "webp", "svg", "heic", "bmp", "tif", "tiff",
            ]
            .contains(&extension.to_ascii_lowercase().as_str())
        })
}

fn connect(path: &Path) -> Result<UnixStream, Failure> {
    let stream = UnixStream::connect(path).map_err(|error| unreachable(path, &error))?;
    stream
        .set_read_timeout(Some(CLIENT_WAIT))
        .and_then(|()| stream.set_write_timeout(Some(CLIENT_WAIT)))
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    Ok(stream)
}

fn exchange_import(
    writer: &mut UnixStream,
    reader: &mut BufReader<UnixStream>,
    request: &Request,
    sources: &[Source],
) -> Result<Response, Failure> {
    let header =
        serde_json::to_vec(request).map_err(|error| Failure::new("failed", error.to_string()))?;
    writer
        .write_all(&header)
        .and_then(|()| writer.write_all(b"\n"))
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    for source in sources {
        write_record(
            writer,
            "markdown",
            None,
            &source.path,
            &source.disk,
            source.bytes,
        )?;
    }
    write_end(writer)?;
    let mut answer = String::new();
    reader
        .read_line(&mut answer)
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    let wanted: Value = serde_json::from_str(&answer)
        .map_err(|_| Failure::new("failed", "Liquid's answer is no JSON."))?;
    if wanted.get("wants").is_none() {
        return serde_json::from_value(wanted)
            .map_err(|_| Failure::new("failed", "Liquid's answer is no response."));
    }
    for want in wanted["wants"].as_array().into_iter().flatten() {
        let (Some(from), Some(path)) = (want["from"].as_str(), want["path"].as_str()) else {
            continue;
        };
        let Some(source) = sources.iter().find(|source| source.path == from) else {
            continue;
        };
        let disk = source.base.join(path);
        let inside = disk
            .canonicalize()
            .is_ok_and(|real| real.starts_with(&source.root));
        if inside && disk.is_file() && is_image(path) {
            let bytes = size_of(&disk)?;
            write_record(writer, "image", Some(from), path, &disk, bytes)?;
        }
    }
    write_end(writer)?;
    read_response(reader)
}

fn write_record(
    writer: &mut UnixStream,
    kind: &str,
    from: Option<&str>,
    path: &str,
    disk: &Path,
    bytes: u64,
) -> Result<(), Failure> {
    let failed =
        |error: std::io::Error| Failure::new("failed", format!("{}: {error}", disk.display()));
    let header = json!({"kind": kind, "from": from, "path": path, "bytes": bytes});
    writer
        .write_all(format!("{header}\n").as_bytes())
        .map_err(failed)?;
    let mut file = File::open(disk).map_err(failed)?;
    let meta = file.metadata().map_err(failed)?;
    if !meta.is_file() || meta.len() != bytes {
        return Err(Failure::new(
            "failed",
            format!("{} changed while it was read", disk.display()),
        ));
    }
    let sent = std::io::copy(&mut Read::take(&mut file, bytes), writer).map_err(failed)?;
    if sent != bytes {
        return Err(Failure::new(
            "failed",
            format!("{} changed while it was read", disk.display()),
        ));
    }
    Ok(())
}

fn write_end(writer: &mut UnixStream) -> Result<(), Failure> {
    writer
        .write_all(b"{\"kind\":\"end\"}\n")
        .map_err(|error| Failure::new("failed", error.to_string()))
}

fn read_response(reader: &mut BufReader<UnixStream>) -> Result<Response, Failure> {
    let mut answer = String::new();
    reader
        .read_line(&mut answer)
        .map_err(|error| Failure::new("failed", error.to_string()))?;
    serde_json::from_str(&answer).map_err(|_| Failure::new("failed", "Liquid's answer is no JSON."))
}
