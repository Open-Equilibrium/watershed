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
pub const CODE_LINK: &str = "liquid://code/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub name: &'static str,
    pub usage: &'static str,
    pub fields: &'static [&'static str],
    pub valued: &'static [&'static str],
    pub switches: &'static [&'static str],
}

macro_rules! commands {
    ($($name:literal => $usage:literal, $fields:expr, $valued:expr, $switches:expr;)*) => {
        pub const COMMANDS: &[Command] = &[$(Command {
            name: $name,
            usage: concat!("liq ", $name, $usage),
            fields: &$fields,
            valued: &$valued,
            switches: &$switches,
        }),*];
    };
}

commands! {
    "status" => "", [], [], [];
    "pages" => "", [], [], [];
    "page read" => " <page>", ["page"], [], [];
    "page edit" => " <page> --version <version>", ["page"], ["version"], [];
    "page new" => " <title> [--template <template>] [--under <page>]",
        ["title"], ["template", "under"], [];
    "page import" => " <file-or-folder>... [--under <page>]", ["paths"], ["under"], [];
    "templates" => "", [], [], [];
    "code read" => " <code>", ["code"], [], [];
    "code set" => " <code>", ["code"], [], [];
    "tables" => "", [], [], [];
    "sources" => "", [], [], [];
    "table read" => " <table>", ["table"], [], [];
    "table rows" => " <table> [--where field=value] [--sort field[:desc]] [--limit n] [--cursor c]",
        ["table"], ["where", "sort", "limit", "cursor"], [];
    "table new" => " <page> <name>", ["page", "name"], [], [];
    "field add" => " <table> <name> [--kind kind] [--option name]... [--several] [--to table] [--formula text] [--prefix prefix]",
        ["table", "name"], ["kind", "option", "to", "formula", "prefix"], ["several"];
    "field set" => " <table> <field> --name name | --kind kind | --holds one|several | --formula text",
        ["table", "field"], ["name", "kind", "holds", "formula"], [];
    "field rm" => " <table> <field>", ["table", "field"], [], [];
    "option add" => " <table> <field> <name>", ["table", "field", "name"], [], [];
    "option set" => " <table> <field> <option> <name>", ["table", "field", "option", "name"], [], [];
    "option rm" => " <table> <field> <option>", ["table", "field", "option"], [], [];
    "view new" => " <page> <table> [--name name] [--layout table|board|calendar] [--group field] [--date field] [--where field=value]... [--sort field[:desc]]...",
        ["page", "table"], ["name", "layout", "group", "date", "where", "sort"], [];
    "view tab" => " <view> <name> [--layout table|board|calendar] [--group field] [--date field] [--where field=value]... [--sort field[:desc]]...",
        ["view", "name"], ["layout", "group", "date", "where", "sort"], [];
    "view set" => " <view> [--tab name] [--name name] [--layout table|board|calendar] [--group field] [--date field] [--where field=value]... [--sort field[:desc]]... [--clear group|date|where|sort]...",
        ["view"], ["tab", "name", "layout", "group", "date", "where", "sort", "clear"], [];
    "view rows" => " <view> [--tab name] [--where column=value] [--sort column[:desc]] [--limit n] [--cursor c]",
        ["view"], ["tab", "where", "sort", "limit", "cursor"], [];
    "row add" => " <table> [--set field=value]...", ["table"], ["set"], [];
    "row set" => " <table> <row> [--set field=value]... [--add field=value]... [--remove field=value]...",
        ["table", "row"], ["set", "add", "remove"], [];
    "row rm" => " <table> <row>", ["table", "row"], [], [];
    "proposals" => "", [], [], [];
    "history" => " [--mine] [--limit n]", [], ["limit"], ["mine"];
    "apps" => "", [], [], [];
    "app new" => " <page> <name>", ["page", "name"], [], [];
    "app read" => " <app>", ["app"], [], [];
    "app draft write" => " <app> <path> [--file <file>]", ["app", "path"], ["file"], [];
    "app draft rm" => " <app> <path>", ["app", "path"], [], [];
    "app draft summary" => " <app> <one line>", ["app", "summary"], [], [];
    "app draft connect" => " <app> <alias> <table>", ["app", "alias", "table"], [], [];
    "app draft disconnect" => " <app> <alias>", ["app", "alias"], [], [];
    "app check" => " <app> [--done]", ["app"], [], ["done"];
    "app press" => " <app> \"#<id>\" [--value <value>]", ["app", "element"], ["value"], [];
    "app run" => " <app> <action> [--args <json>]", ["app", "action"], ["args"], [];
}

pub const TOPICS: &[&str] = &["workspace", "tables", "apps"];

const WORKSPACE: &str = "Every command runs through the thread's grant. A failure prints one JSON line with an error code:
no_thread: T3CODE_THREAD_ID is not set: liq runs only inside a T3 Code agent thread
no_grant: the person has not allowed this thread in Liquid's Chat yet; the request waits there
denied: the person denied this thread, or its Role does not allow the action; do not retry it
not_allowed: Liquid does not allow the action
not_found: nothing has that id or name
ambiguous: more than one item has that name; the message lists their ids
conflict: a later change got there first; read again before you retry
limit: a limit is reached; App and channel limits also name the limit and its value
usage: the arguments are wrong; the message shows the usage
bad_value: a value does not fit its field
unsupported: the field cannot be set from liq
unknown_command: liq has no such command
refused: Liquid refused the change; the message says why
no_change: the change would change nothing
no_check: check the draft first with app check
check_failed: the check found errors; fix them and check again
app: the App refused the call; the message says why
failed: Liquid could not do it; the message says why
not_running: Liquid is not running; open the Workspace in Liquid
channel_off: Liquid's channel is off; the message gives the reason
permission_denied: a sandbox or the file permissions deny liq the channel
busy: the channel serves too many clients at once, or Liquid is still connecting to this computer's agent host; try again
too_large: a request or an answer is over the channel's limit
bad_request: the channel could not read the request
forbidden: only the account that runs Liquid may use the channel
closed: the Workspace is closed
stopped: Liquid stopped serving the Workspace
A change that waits for the person returns {\"proposal\": id}; the person allows or denies it in Liquid. Deletions, permission, grant and automation changes wait when the Role marks them sensitive.\nPages and text are Markdown: page read returns a Page as Markdown with its version, page import takes Markdown files or folders.\npage edit changes an existing Page: it takes [{\"old\": passage, \"new\": passage}] as JSON on stdin and --version as page read gave it, at most 100 passages, all or none. old is copied exactly from the Markdown and stands there once; an empty old adds new at the Page's end, an empty new removes old. Give the smallest passages that change: everything else stays as the person left it. The title, a Table's rows and Apps are not text of the Page. A calculated value reads as a link such as [42](liquid://value/abc): copy the link where the value shall stand, once; without its link the value is removed, and removed in the answer counts them; a bare 42 is plain text. conflict means the passage changed after that version: read the Page again. The answer gives the new version, or read_again when the Page also changed elsewhere since that version: read it before the next edit. The person sees each change marked and keeps or reverts it.\nliq templates lists the templates you may use: area is null for one that ships with Liquid, tables are new for each Page and shares are Tables that every Page shows. page new --template makes a Page from one, with its Tables and Automations. One with automations comes as a proposal; they arrive switched off, and only a person chooses their agent host, project and access and switches them on.\nA Code document (a skill's file or an MCP server's config) is read with code read; code set takes its full new text on stdin. An agent's change to one waits in Liquid: a review change the person keeps or reverts, or a proposal the person allows or denies.\nliq sources lists the GitHub repository Sources only: id, name, repository (owner/name) and View tabs with id, list, name, link, url (the tab on GitHub) and partly (true when a filter has no GitHub qualifier). It never lists rows; read them on GitHub, for example with gh.\n";

const TABLES: &str = "\
Rows are read with table rows (filters, sorts, a limit and a cursor) and changed with row add, row set and row rm.
A row can have a Page of its own with more text: table rows then gives its id as \"page\", and page read takes that id or the row's id. A row Page belongs to its row: it has no title of its own and is not listed by pages.
table rows returns a cursor while more rows remain: pass it back as --cursor to read the next page.
A Table can give its rows IDs such as APP-142 (a field of the kind id, which cannot be set): use one wherever a command takes a row or a row's Page.
A Table's fields are named by their name or id in --set field=value and --where field=value.
A select or link field holds one value or several; table read tells which (\"several\"). Set several as a list: --set 'Labels=[\"Export\",\"Safari\"]'; an empty list clears it. row set --add Labels=Export and --remove Labels=Export change one value and leave the others. A link takes a row's id, or its title when only one row has it.
--where Labels=Export finds the rows that have the value, also among others; a list finds those with any of its values. --where Labels!=Export finds the others, --where Labels= those without a value.
table read <table> returns its fields (name, kind, the prefix of an id, the option names of a select, the table a link leads to, and the formula text where there is one) and the Views that show it.
A View can show the rows of several Tables. view rows <view> reads them as its tab does, also for a View of one Table: each row names its table and its cells by column. Change a row with row set in its own table. incomplete is true when the View has Tables you may not read: their rows, counts and names are left out.
table new makes a Table at the end of a Page. Its fields come as JSON on stdin: [{\"name\": \"Task\"}, {\"name\": \"State\", \"kind\": \"select\", \"options\": [\"Open\", \"Done\"]}, {\"name\": \"Customer\", \"kind\": \"link\", \"table\": \"Customers\"}, {\"name\": \"ID\", \"kind\": \"id\", \"prefix\": \"APP\"}]. The first field is the row's title and holds text; \"several\": true lets a select or link hold several values.
field add adds one field: --kind text (the default), number, select, date, checkbox, link (with --to), formula (with --formula) or id (with --prefix). A formula names fields as {Price} * {Count} and those of linked rows as a list: SUM({Customer}.{Rate}).
field set changes one thing at a time. A change that would lose or alter values now, and every field rm and option rm, waits for the person.
A View shows a Table as a table, a board (needs --group) or a calendar (needs --date). view new adds one to the end of a Page, view tab adds a tab to a View, view set changes a tab; what you leave out stays. --where and --sort replace those the tab has. table read shows each tab's layout, group, date and sort.
";

const WORKFLOW: &str = "\
Build an App as a draft; a person reviews and applies it in Liquid. Agents never apply a draft.
1. Make the App on a Page: liq app new <page> <name>. It starts as a small working App; replace its files.
2. Write each file: liq app draft write <app> <path> --file <file>. Without --file, liq reads the text from stdin.
3. An existing Table is reached through a connection the App declares (connection() in app.ts): liq app draft connect <app> <alias> <table> binds it in the draft; liq app draft disconnect <app> <alias> removes it. You must be able to read the Table. The check and the apply use the draft's bindings.
4. liq app check <app>: builds the draft, runs it on test data in a copy and lists the UI with #ids. Never use liq app run while checking: it changes real data.
5. Fix every error it reports, then press through the UI: liq app press <app> \"#<id>\" [--value v].
6. When a check runs clean: liq app check <app> --done.
7. liq app draft summary <app> \"<one line>\", then tell the person to review and apply the draft.
8. To show an App in your reply, put a link to the ref that app new and app read print on a line of its own: [<name>](<ref>). Liquid shows the App live there.
Every command prints one JSON line; a failure carries a code and the message, and App and channel limits also name the limit and its value.
";

pub fn usage_line() -> String {
    let head = |cmd: &Command| cmd.name.split(' ').next().unwrap_or_default();
    let mut groups = Vec::new();
    for group in COMMANDS.chunk_by(|a, b| head(a) == head(b)) {
        let mut subs: Vec<_> = group
            .iter()
            .filter_map(|cmd| cmd.name.split(' ').nth(1))
            .collect();
        subs.dedup();
        let name = head(&group[0]);
        groups.push(if subs.is_empty() {
            name.to_owned()
        } else {
            format!("{name} {}", subs.join("|"))
        });
    }
    format!(
        "usage: liq {} | help {}|--agent",
        groups.join(" | "),
        TOPICS.join("|")
    )
}

fn topic_of(name: &str) -> &'static str {
    match name.split(' ').next() {
        Some("table" | "tables" | "field" | "option" | "row" | "view") => "tables",
        Some("app" | "apps") => "apps",
        _ => "workspace",
    }
}

pub fn topic_reference(topic: &str) -> Option<String> {
    let prose = match topic {
        "workspace" => WORKSPACE,
        "tables" => TABLES,
        "apps" => WORKFLOW,
        _ => return None,
    };
    Some(reference(prose, Some(topic)))
}

pub fn agent_reference() -> String {
    reference(&format!("{WORKSPACE}{TABLES}{WORKFLOW}"), None)
}

fn reference(prose: &str, topic: Option<&str>) -> String {
    let mut text = format!("{prose}\nCommands:\n");
    for command in COMMANDS {
        if topic.is_none_or(|name| name == topic_of(command.name)) {
            text.push_str(&format!("  {}\n", command.usage));
        }
    }
    if topic.is_none_or(|name| name == "apps") {
        text.push_str("\nApp SDK (app.ts and ui.tsx import from liquid:app):\n");
        text.push_str(SDK_DECLARATIONS);
        text.push_str("\nApp limits:\n\n");
        text.push_str(&app_limits_table());
    }
    text
}

pub fn app_limits_table() -> String {
    macro_rules! limits {
        ($($name:ident => $meaning:literal),*) => {
            format!(concat!(
                "| Constant | Value | Meaning |\n|---|---|---|\n",
                $("| `", stringify!($name), "` | {} | ", $meaning, " |\n",)*
            ), $($name),*)
        };
    }
    limits! {
        MAX_APP_BYTES => "bytes of all files of one App",
        MAX_FIELDS => "fields of one App Table",
        MAX_SUMMARY_BYTES => "bytes of a draft summary",
        APP_PAGE_ROWS => "rows a list() returns when it sets no limit",
        MAX_APP_PAGE_ROWS => "rows one list() call may ask for",
        CPU_TIME_LIMIT_MS => "CPU milliseconds of one call",
        WALL_CLOCK_LIMIT_MS => "wall-clock milliseconds of one call",
        MEMORY_LIMIT_BYTES => "memory of one App worker",
        STACK_LIMIT_BYTES => "stack of one App worker",
        MAX_REQUEST_BYTES => "bytes of one request to Liquid's channel",
        MAX_WORKER_REQUEST_BYTES => "bytes of one request to the worker",
        MAX_WORKER_RESPONSE_BYTES => "bytes of one answer from the worker",
        BUILD_CACHE_BYTES => "bytes of built code kept in memory",
        MAX_READ_ROWS_PER_CALL => "rows one call may read",
        MAX_READ_BYTES_PER_CALL => "bytes one call may read",
        MAX_WRITES_PER_CALL => "writes one call may make",
        MAX_WRITE_BYTES_PER_CALL => "bytes one call may write",
        MAX_VIEW_NODES => "elements of one view",
        MAX_VIEW_BYTES => "bytes of one view"
    }
}
