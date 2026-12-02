use Operands::{AtLeast, Exactly};
use liquid_app_runtime::{
    BUILD_CACHE_BYTES, CPU_TIME_LIMIT_MS, MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL,
    MAX_VIEW_BYTES, MAX_VIEW_NODES, MAX_WORKER_REQUEST_BYTES, MAX_WORKER_RESPONSE_BYTES,
    MAX_WRITE_BYTES_PER_CALL, MAX_WRITES_PER_CALL, MEMORY_LIMIT_BYTES, SDK_DECLARATIONS,
    STACK_LIMIT_BYTES, WALL_CLOCK_LIMIT_MS,
};

use crate::MAX_REQUEST_BYTES;

pub const MAX_APP_BYTES: usize = 1024 * 1024;
pub const MAX_SUMMARY_BYTES: usize = 200;
pub const MAX_FIELDS: usize = 500;
pub const APP_PAGE_ROWS: usize = 100;
pub const MAX_APP_PAGE_ROWS: usize = 500;

/// One liq command: its words, its usage line and the operands and flags its arguments take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub name: &'static str,
    pub usage: &'static str,
    pub operands: Operands,
    pub valued: &'static [&'static str],
    pub switches: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operands {
    Exactly(usize),
    AtLeast(usize),
}

impl Command {
    const fn new(
        name: &'static str,
        usage: &'static str,
        operands: Operands,
        valued: &'static [&'static str],
        switches: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            usage,
            operands,
            valued,
            switches,
        }
    }
}

/// The one list of liq commands: the usage line, the help and the argument parser all derive from it.
pub const COMMANDS: &[Command] = &[
    Command::new("status", "liq status", Exactly(0), &[], &[]),
    Command::new("pages", "liq pages", Exactly(0), &[], &[]),
    Command::new("page read", "liq page read <page>", Exactly(1), &[], &[]),
    Command::new(
        "page new",
        "liq page new <title> [--under <page>]",
        Exactly(1),
        &["under"],
        &[],
    ),
    Command::new(
        "page import",
        "liq page import <file-or-folder>... [--under <page>]",
        AtLeast(1),
        &["under"],
        &[],
    ),
    Command::new("tables", "liq tables", Exactly(0), &[], &[]),
    Command::new("table read", "liq table read <table>", Exactly(1), &[], &[]),
    Command::new(
        "table rows",
        "liq table rows <table> [--where field=value] [--sort field[:desc]] [--limit n] [--cursor c]",
        Exactly(1),
        &["where", "sort", "limit", "cursor"],
        &[],
    ),
    Command::new(
        "row add",
        "liq row add <table> [--set field=value]...",
        Exactly(1),
        &["set"],
        &[],
    ),
    Command::new(
        "row set",
        "liq row set <table> <row> [--set field=value]...",
        Exactly(2),
        &["set"],
        &[],
    ),
    Command::new("row rm", "liq row rm <table> <row>", Exactly(2), &[], &[]),
    Command::new("proposals", "liq proposals", Exactly(0), &[], &[]),
    Command::new(
        "history",
        "liq history [--mine] [--limit n]",
        Exactly(0),
        &["limit"],
        &["mine"],
    ),
    Command::new("apps", "liq apps", Exactly(0), &[], &[]),
    Command::new("app new", "liq app new <page> <name>", Exactly(2), &[], &[]),
    Command::new("app read", "liq app read <app>", Exactly(1), &[], &[]),
    Command::new(
        "app draft write",
        "liq app draft write <app> <path> [--file <file>]",
        Exactly(2),
        &["file"],
        &[],
    ),
    Command::new(
        "app draft rm",
        "liq app draft rm <app> <path>",
        Exactly(2),
        &[],
        &[],
    ),
    Command::new(
        "app draft summary",
        "liq app draft summary <app> <one line>",
        Exactly(2),
        &[],
        &[],
    ),
    Command::new(
        "app draft connect",
        "liq app draft connect <app> <alias> <table>",
        Exactly(3),
        &[],
        &[],
    ),
    Command::new(
        "app draft disconnect",
        "liq app draft disconnect <app> <alias>",
        Exactly(2),
        &[],
        &[],
    ),
    Command::new(
        "app check",
        "liq app check <app> [--done]",
        Exactly(1),
        &[],
        &["done"],
    ),
    Command::new(
        "app press",
        "liq app press <app> #<id> [--value <value>]",
        Exactly(2),
        &["value"],
        &[],
    ),
    Command::new(
        "app run",
        "liq app run <app> <action> [--args <json>]",
        Exactly(2),
        &["args"],
        &[],
    ),
];

pub const TOPICS: &[&str] = &["workspace", "tables", "apps"];

const WORKSPACE: &str = "\
Every command runs through the thread's grant. Failures print one JSON line with an error code:
no_grant: the person has not allowed this thread in Liquid's Chat yet; a request is waiting there.
denied: the person denied this thread, or its Role does not allow the action. Do not retry it.
not_allowed, not_found, conflict, limit, failed: as the message says.
A change that waits for the person returns {\"proposal\": id}; the person allows or denies it in Liquid. Deletions, permission, grant and automation changes wait when the Role marks them sensitive.
Pages and text are Markdown: page read returns a Page as Markdown, page import takes Markdown files or folders.
";

const TABLES: &str = "\
Rows are read with table rows (filters, sorts, a limit and a cursor) and changed with row add, row set and row rm.
A Table's fields are named by their name or id in --set field=value and --where field=value.
table read <table> returns its fields (name, kind, the option names of a select, and the formula text where there is one) and the Views that show it.
";

const WORKFLOW: &str = "\
Build an App as a draft; a person reviews and applies it in Liquid. Agents never apply a draft.
1. Write each file: liq app draft write <app> <path> --file <file> (or pipe the text on stdin).
2. An existing Table is reached through a connection the App declares (connection() in app.ts): liq app draft connect <app> <alias> <table> binds it in the draft; liq app draft disconnect <app> <alias> removes it. You must be able to read the Table. The check and the apply use the draft's bindings.
3. liq app check <app>: builds the draft, runs it on test data in a copy and lists the UI with #ids.
4. Fix every error it reports, then press through the UI: liq app press <app> #<id> [--value v].
5. When a check runs clean: liq app check <app> --done.
6. liq app draft summary <app> \"<one line>\", then tell the person to review and apply the draft.
Every command prints one JSON line; a failure carries a code, the message and, for a limit, its value.
";

/// The usage line liq prints with its errors: each command's words, grouped by the first word.
pub fn usage_line() -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for command in COMMANDS {
        let mut words = command.name.split(' ');
        let head = words.next().unwrap_or_default();
        let group = match groups.iter().position(|(known, _)| *known == head) {
            Some(index) => index,
            None => {
                groups.push((head, Vec::new()));
                groups.len() - 1
            }
        };
        if let Some(second) = words.next() {
            let subs = &mut groups[group].1;
            if !subs.contains(&second) {
                subs.push(second);
            }
        }
    }
    let commands: Vec<String> = groups
        .iter()
        .map(|(head, subs)| match subs.is_empty() {
            true => (*head).to_owned(),
            false => format!("{head} {}", subs.join("|")),
        })
        .collect();
    format!(
        "usage: liq {} | help {}|--agent",
        commands.join(" | "),
        TOPICS.join("|")
    )
}

fn topic_of(name: &str) -> &'static str {
    match name.split(' ').next() {
        Some("table" | "tables" | "row") => "tables",
        Some("app" | "apps") => "apps",
        _ => "workspace",
    }
}

pub fn topic_reference(topic: &str) -> Option<String> {
    let (prose, names): (&str, &[&str]) = match topic {
        "workspace" => (WORKSPACE, &["workspace"]),
        "tables" => (TABLES, &["tables"]),
        "apps" => (WORKFLOW, &["apps"]),
        _ => return None,
    };
    let mut text = format!("{prose}\nCommands:\n");
    for command in COMMANDS {
        if names.contains(&topic_of(command.name)) {
            text.push_str(&format!("  {}\n", command.usage));
        }
    }
    if topic == "apps" {
        text.push_str("\nApp SDK (app.ts and ui.tsx import from liquid:app):\n");
        text.push_str(SDK_DECLARATIONS);
        text.push_str("\nApp limits:\n\n");
        text.push_str(&app_limits_table());
    }
    Some(text)
}

pub fn app_limits() -> Vec<(&'static str, u64, &'static str)> {
    vec![
        (
            "MAX_APP_BYTES",
            MAX_APP_BYTES as u64,
            "bytes of all files of one App",
        ),
        ("MAX_FIELDS", MAX_FIELDS as u64, "fields of one App Table"),
        (
            "MAX_SUMMARY_BYTES",
            MAX_SUMMARY_BYTES as u64,
            "bytes of a draft summary",
        ),
        (
            "APP_PAGE_ROWS",
            APP_PAGE_ROWS as u64,
            "rows of one view page",
        ),
        (
            "MAX_APP_PAGE_ROWS",
            MAX_APP_PAGE_ROWS as u64,
            "rows one page may ask for",
        ),
        (
            "CPU_TIME_LIMIT_MS",
            CPU_TIME_LIMIT_MS,
            "CPU milliseconds of one call",
        ),
        (
            "WALL_CLOCK_LIMIT_MS",
            WALL_CLOCK_LIMIT_MS,
            "wall-clock milliseconds of one call",
        ),
        (
            "MEMORY_LIMIT_BYTES",
            MEMORY_LIMIT_BYTES as u64,
            "memory of one App worker",
        ),
        (
            "STACK_LIMIT_BYTES",
            STACK_LIMIT_BYTES as u64,
            "stack of one App worker",
        ),
        (
            "MAX_REQUEST_BYTES",
            MAX_REQUEST_BYTES as u64,
            "bytes of one request to Liquid's channel",
        ),
        (
            "MAX_WORKER_REQUEST_BYTES",
            MAX_WORKER_REQUEST_BYTES as u64,
            "bytes of one request to the worker",
        ),
        (
            "MAX_WORKER_RESPONSE_BYTES",
            MAX_WORKER_RESPONSE_BYTES as u64,
            "bytes of one answer from the worker",
        ),
        (
            "BUILD_CACHE_BYTES",
            BUILD_CACHE_BYTES as u64,
            "bytes of built code kept in memory",
        ),
        (
            "MAX_READ_ROWS_PER_CALL",
            MAX_READ_ROWS_PER_CALL as u64,
            "rows one call may read",
        ),
        (
            "MAX_READ_BYTES_PER_CALL",
            MAX_READ_BYTES_PER_CALL as u64,
            "bytes one call may read",
        ),
        (
            "MAX_WRITES_PER_CALL",
            MAX_WRITES_PER_CALL as u64,
            "writes one call may make",
        ),
        (
            "MAX_WRITE_BYTES_PER_CALL",
            MAX_WRITE_BYTES_PER_CALL as u64,
            "bytes one call may write",
        ),
        (
            "MAX_VIEW_NODES",
            MAX_VIEW_NODES as u64,
            "elements of one view",
        ),
        ("MAX_VIEW_BYTES", MAX_VIEW_BYTES as u64, "bytes of one view"),
    ]
}

pub fn app_limits_table() -> String {
    let mut table = String::from("| Constant | Value | Meaning |\n|---|---|---|\n");
    for (name, value, meaning) in app_limits() {
        table.push_str(&format!("| `{name}` | {value} | {meaning} |\n"));
    }
    table
}

pub fn agent_reference() -> String {
    let mut text = format!("{WORKFLOW}\nCommands:\n");
    for command in COMMANDS {
        text.push_str(&format!("  {}\n", command.usage));
    }
    text.push_str("\nApp SDK (app.ts and ui.tsx import from liquid:app):\n");
    text.push_str(SDK_DECLARATIONS);
    text.push_str("\nApp limits:\n\n");
    text.push_str(&app_limits_table());
    text
}
