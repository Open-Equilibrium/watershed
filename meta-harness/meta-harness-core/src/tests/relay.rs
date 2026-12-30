use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, Lines, ReadHalf,
};
use tokio::sync::oneshot;

use super::{Dir, ended, until, within};
use crate::ToolChoice;
use crate::config::{HostValues, ServerTools};
use crate::relay::{Choices, Server, look, serve};
use crate::service::tools::{Maker, filled, maker};
use crate::{McpServer, ValueKind};

const PYTHON: &str = "/usr/bin/python3";

type Choice = Result<Option<ToolChoice>, String>;

struct Told {
    choice: Mutex<Choice>,
    saw: Mutex<Vec<ServerTools>>,
}

impl Choices for Arc<Told> {
    async fn choice(&self) -> Choice {
        self.choice.lock().unwrap().clone()
    }

    async fn saw(&self, tools: ServerTools) {
        self.saw.lock().unwrap().push(tools);
    }
}

fn fixture(mode: &str, log: &Path) -> Vec<String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_server.py");
    [&script, Path::new(mode), log]
        .map(|part| part.to_string_lossy().into_owned())
        .into()
}

fn command(mode: &str, log: &Path) -> Server {
    Server::Command {
        command: PYTHON.to_owned(),
        args: fixture(mode, log),
        env: Vec::new(),
    }
}

struct Agent {
    to: Option<tokio::io::WriteHalf<DuplexStream>>,
    from: Lines<BufReader<ReadHalf<DuplexStream>>>,
    told: Arc<Told>,
    stop: Option<oneshot::Sender<()>>,
    relay: tokio::task::JoinHandle<Result<(), String>>,
    next: u64,
}

impl Agent {
    fn start(server: Server, choice: Choice) -> Self {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let (from, to) = tokio::io::split(ours);
        let told = Arc::new(Told {
            choice: Mutex::new(choice),
            saw: Mutex::default(),
        });
        let (stop, stopped) = oneshot::channel();
        let choices = told.clone();
        let relay = tokio::spawn(async move {
            let (asks, out) = tokio::io::split(theirs);
            let stopped = async { drop(stopped.await) };
            serve(BufReader::new(asks), out, "docs", server, &choices, stopped).await
        });
        Self {
            to: Some(to),
            from: BufReader::new(from).lines(),
            told,
            stop: Some(stop),
            relay,
            next: 0,
        }
    }

    async fn say(&mut self, line: &str) {
        let line = format!("{line}\n");
        self.to
            .as_mut()
            .unwrap()
            .write_all(line.as_bytes())
            .await
            .unwrap();
    }

    async fn heard(&mut self) -> String {
        within("the relay", self.from.next_line())
            .await
            .unwrap()
            .unwrap()
    }

    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let asked = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        self.say(&asked.to_string()).await;
        let answer: Value = serde_json::from_str(&self.heard().await).unwrap();
        assert_eq!(answer["id"], self.next, "{answer}");
        answer
    }

    async fn begin(&mut self) -> Value {
        let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {}});
        let begun = self.ask("initialize", hello).await;
        self.say(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .await;
        begun
    }

    async fn tools(&mut self) -> Vec<String> {
        let (mut names, mut cursor) = (Vec::new(), Value::Null);
        loop {
            let page = self.ask("tools/list", json!({"cursor": cursor})).await;
            for tool in page["result"]["tools"].as_array().unwrap() {
                names.push(tool["name"].as_str().unwrap().to_owned());
            }
            cursor = page["result"]["nextCursor"].clone();
            if cursor.is_null() {
                return names;
            }
        }
    }

    async fn call(&mut self, tool: &str) -> String {
        let answer = self
            .ask("tools/call", json!({"name": tool, "arguments": {}}))
            .await;
        let text = answer["result"]["content"][0]["text"].as_str();
        let text = text
            .or(answer["error"]["message"].as_str())
            .unwrap()
            .to_owned();
        assert_eq!(
            answer["result"]["isError"] == true,
            !text.starts_with("ran"),
            "{answer}"
        );
        text
    }

    async fn leave(mut self) {
        self.to = None;
        drop(self.from);
        within("the relay's end", self.relay)
            .await
            .unwrap()
            .unwrap();
    }
}

fn logged(log: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

fn selected(tools: &[(&str, bool)]) -> ToolChoice {
    let tools = tools.iter().map(|(name, on)| ((*name).to_owned(), *on));
    ToolChoice::Selected(tools.collect())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_sees_and_calls_only_the_tools_its_set_gives() {
    let every = [
        "read_thing",
        "twin",
        "write_thing",
        "unmarked",
        "twin",
        "bad\u{202E}name",
    ];
    let writing = selected(&[("write_thing", true), ("read_thing", false)]);
    for (choice, shown, runs) in [
        (
            Ok(Some(ToolChoice::All)),
            &every[..],
            &["read_thing", "write_thing", "unmarked", "twin"][..],
        ),
        (
            Ok(Some(ToolChoice::ReadOnly)),
            &["read_thing", "twin"],
            &["read_thing"],
        ),
        (Ok(Some(writing)), &["write_thing"], &["write_thing"]),
        (Ok(None), &[], &[]),
        (Err("no answer".to_owned()), &[], &[]),
    ] {
        let dir = Dir::new();
        let log = dir.join("log");
        let mut agent = Agent::start(command("lines", &log), choice.clone());
        agent.begin().await;
        assert_eq!(agent.tools().await, shown, "{choice:?}");
        for tool in ["read_thing", "write_thing", "unmarked", "twin"] {
            let said = agent.call(tool).await;
            if runs.contains(&tool) {
                assert_eq!(said, format!("ran {tool}"), "{choice:?}");
            } else {
                let refused = format!("Meta-Harness refused {tool} ");
                assert!(said.starts_with(&refused), "{choice:?} {said}");
            }
        }
        let called = logged(&log).into_iter();
        let called = called.filter_map(|line| Some(line.strip_prefix("tools/call ")?.to_owned()));
        assert_eq!(called.collect::<Vec<_>>(), runs, "{choice:?}");
        let starts = matches!(choice, Ok(Some(_)));
        assert_eq!(log.exists(), starts, "{choice:?}");
        let told = agent.told.saw.lock().unwrap().clone();
        assert_eq!(told.len(), usize::from(starts));
        for seen in told {
            let named = seen
                .tools
                .iter()
                .map(|tool| (tool.name.as_str(), tool.reads));
            let marks = [
                ("read_thing", true),
                ("twin", false),
                ("write_thing", false),
                ("unmarked", false),
            ];
            assert_eq!(named.collect::<Vec<_>>(), marks);
            assert_eq!(seen.tools[0].description, "Reads <b>one</b> thing");
        }
        agent.leave().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_choice_can_recover_but_an_off_server_waits_for_a_new_session() {
    for initial in [Ok(None), Err("not ready".to_owned())] {
        let dir = Dir::new();
        let log = dir.join("log");
        let mut agent = Agent::start(command("lines", &log), initial.clone());
        agent.begin().await;
        assert!(agent.tools().await.is_empty());
        assert!(agent.call("write_thing").await.contains("refused"));
        assert!(!log.exists());
        *agent.told.choice.lock().unwrap() = Ok(Some(ToolChoice::ReadOnly));
        if initial.is_ok() {
            assert!(agent.tools().await.is_empty());
            assert!(agent.call("read_thing").await.contains("next session"));
            assert!(!log.exists());
        } else {
            assert_eq!(agent.tools().await, ["read_thing", "twin"]);
            assert!(agent.call("write_thing").await.contains("refused"));
            assert_eq!(agent.call("read_thing").await, "ran read_thing");
            assert_eq!(
                logged(&log),
                [
                    "initialize",
                    "notifications/initialized",
                    "tools/list",
                    "tools/list",
                    "tools/call read_thing",
                ]
            );
        }
        agent.leave().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_new_call_can_run_after_the_service_answers() {
    let web = Web::start().await;
    let mut agent = Agent::start(web.at("/", None), Err("not ready".to_owned()));
    agent.begin().await;
    assert!(agent.call("write_thing").await.contains("refused"));
    *agent.told.choice.lock().unwrap() = Ok(Some(selected(&[("read_thing", true)])));
    assert_eq!(agent.call("read_thing").await, "ran read_thing");
    agent.leave().await;
    let calls = logged(&web.log)
        .into_iter()
        .filter(|line| line.starts_with("tools/call"));
    assert_eq!(calls.collect::<Vec<_>>(), ["tools/call read_thing"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_refusal_or_sign_in_never_opens_the_server_to_calls() {
    let web = Web::start().await;
    for choice in [None, Some(ToolChoice::All)] {
        let mut agent = Agent::start(web.at("/sign-in", None), Err("not ready".to_owned()));
        agent.begin().await;
        *agent.told.choice.lock().unwrap() = Ok(choice.clone());
        let reply = agent.ask("tools/list", json!({})).await;
        if choice.is_none() {
            assert_eq!(reply["result"]["tools"], json!([]));
        } else {
            assert!(
                reply["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("asks to sign in")
            );
            assert!(agent.told.saw.lock().unwrap().last().unwrap().signs_in);
        }
        *agent.told.choice.lock().unwrap() = Ok(Some(ToolChoice::All));
        assert!(agent.call("write_thing").await.contains("refused"));
        agent.leave().await;
    }
    assert!(
        !logged(&web.log)
            .iter()
            .any(|line| line.starts_with("tools/call"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_choice_holds_from_the_next_call_on() {
    let dir = Dir::new();
    let log = dir.join("log");
    let mut agent = Agent::start(command("lines", &log), Ok(Some(ToolChoice::All)));
    agent.begin().await;
    agent.tools().await;
    assert_eq!(agent.call("write_thing").await, "ran write_thing");
    for (choice, reason) in [
        (
            Ok(Some(ToolChoice::ReadOnly)),
            "capability set does not include it",
        ),
        (Ok(None), "docs is off for this thread"),
        (Err("gone".to_owned()), "could not read which tools"),
    ] {
        *agent.told.choice.lock().unwrap() = choice;
        let said = agent.call("write_thing").await;
        assert!(
            said.contains(reason) && said.contains("write_thing"),
            "{said}"
        );
    }
    let calls = logged(&log)
        .into_iter()
        .filter(|line| line.starts_with("tools/call"));
    assert_eq!(calls.collect::<Vec<_>>(), ["tools/call write_thing"]);
    agent.leave().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_single_messages_with_known_tool_methods_reach_the_server() {
    let dir = Dir::new();
    let log = dir.join("log");
    let mut agent = Agent::start(command("lines", &log), Ok(Some(ToolChoice::ReadOnly)));
    agent.begin().await;
    agent.tools().await;
    let call = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"write_thing"}}"#;
    for (line, code) in [
        (format!("[{call}]"), -32600),
        ("not json".to_owned(), -32700),
        (call.replace("tools/call", "tools/call_many"), -32601),
        (call.replace("tools/call", "server/discover"), -32601),
    ] {
        agent.say(&line).await;
        let answer: Value = serde_json::from_str(&agent.heard().await).unwrap();
        assert_eq!(answer["error"]["code"], code, "{line}");
    }
    agent.say(&call.replace(r#""id":7,"#, "")).await;
    agent
        .say(&call.replace(r#""name":"#, r#""name":"read_thing","name":"#))
        .await;
    assert!(agent.heard().await.contains("refused write_thing"));
    let resources = agent.ask("resources/list", json!({})).await;
    assert_eq!(resources["result"]["resources"][0]["name"], "one");
    let kept = [
        "initialize",
        "notifications/initialized",
        "tools/list",
        "tools/list",
        "resources/list",
    ];
    assert_eq!(logged(&log), kept);
    agent.leave().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_tool_keeps_the_order_its_server_wrote() {
    let dir = Dir::new();
    let mut agent = Agent::start(
        command("lines", &dir.join("log")),
        Ok(Some(selected(&[("write_thing", true)]))),
    );
    agent.begin().await;
    agent
        .say(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list","params":{"cursor":"1"}}"#)
        .await;
    let page = agent.heard().await;
    assert!(
        page.contains(r#""properties": {"zone": {}, "area": {}}"#),
        "{page}"
    );
    agent.leave().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_ignores_its_end_leaves_with_the_relay_and_all_it_started() {
    for stopping in [false, true] {
        let dir = Dir::new();
        let log = dir.join("log");
        let mut agent = Agent::start(command("stubborn", &log), Ok(Some(ToolChoice::ReadOnly)));
        agent.begin().await;
        let started = logged(&log)[0].clone();
        let pids: Vec<&str> = started.split(' ').skip(1).collect();
        assert_eq!(pids.len(), 2);
        if stopping {
            agent.stop.take().unwrap().send(()).unwrap();
            within("the relay's end", agent.relay)
                .await
                .unwrap()
                .unwrap();
        } else {
            agent.leave().await;
        }
        until(format!("{pids:?} end"), || {
            pids.iter().all(|pid| ended(pid))
        })
        .await;
    }
}

struct Web {
    _server: tokio::process::Child,
    port: String,
    log: std::path::PathBuf,
    _dir: Dir,
}

impl Web {
    async fn start() -> Self {
        let dir = Dir::new();
        let log = dir.join("log");
        let mut server = tokio::process::Command::new(PYTHON);
        let server = server
            .args(fixture("url", &log))
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        until("the test server".to_owned(), || !logged(&log).is_empty()).await;
        let port = logged(&log)[0].replace("port ", "");
        Self {
            _server: server,
            port,
            log,
            _dir: dir,
        }
    }

    fn at(&self, path: &str, key: Option<&str>) -> Server {
        let key = key.map(|key| ("X-Key".to_owned(), key.to_owned()));
        Server::Url {
            url: format!("http://127.0.0.1:{}{path}", self.port),
            headers: key.into_iter().collect(),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_url_server_gets_its_header_and_a_lost_session_begins_again() {
    let web = Web::start().await;
    let mut agent = Agent::start(
        web.at("/key", Some("right")),
        Ok(Some(ToolChoice::ReadOnly)),
    );
    agent.begin().await;
    assert_eq!(agent.tools().await, ["read_thing", "twin"]);
    assert!(agent.call("write_thing").await.contains("refused"));
    assert_eq!(agent.call("read_thing").await, "ran read_thing");
    agent.leave().await;
    let log = logged(&web.log);
    let begun = |line: &&String| *line == "initialize";
    assert_eq!(log.iter().filter(begun).count(), 2, "{log:?}");
    let sent = log.iter().rfind(|line| !line.starts_with("GET"));
    assert_eq!(sent.unwrap(), "DELETE s2");
    assert!(!log.contains(&"tools/call write_thing".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_is_not_sent_again_when_the_server_refuses_a_new_session() {
    let web = Web::start().await;
    let mut agent = Agent::start(web.at("/full", None), Ok(Some(ToolChoice::All)));
    agent.begin().await;
    for _ in 0..2 {
        let call = json!({"name": "read_thing", "arguments": {}});
        let said = agent.ask("tools/call", call).await.to_string();
        assert!(said.contains("No room for another session"), "{said}");
    }
    agent.leave().await;
    let log = logged(&web.log);
    let count = |line: &str| log.iter().filter(|logged| *logged == line).count();
    let sent = [
        "initialize",
        "notifications/initialized",
        "tools/call read_thing",
    ]
    .map(count);
    assert_eq!(sent, [3, 1, 0], "{log:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_beyond_the_limit_ends_the_relay_and_the_servers_session() {
    let web = Web::start().await;
    let mut agent = Agent::start(web.at("/", None), Ok(Some(ToolChoice::All)));
    agent.begin().await;
    let part = vec![b' '; 1024 * 1024];
    let mut to = agent.to.take().unwrap();
    while to.write_all(&part).await.is_ok() {}
    let ended = within("the relay's end", agent.relay).await.unwrap();
    assert!(ended.unwrap_err().contains("larger than the limit"));
    assert_eq!(logged(&web.log).last().unwrap(), "DELETE s1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_stops_reading_ends_the_relay_instead_of_leaving_calls_open() {
    let dir = Dir::new();
    let mut agent = Agent::start(command("deaf", &dir.join("log")), Ok(Some(ToolChoice::All)));
    let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {}});
    agent.ask("initialize", hello).await;
    let call = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"unmarked"}}"#;
    agent.say(call).await;
    let ended = within("the relay's end", agent.from.next_line()).await;
    assert_eq!(ended.unwrap(), None);
    within("the relay", agent.relay).await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_works_again_after_a_refused_sign_in_is_told_again() {
    let web = Web::start().await;
    let mut agent = Agent::start(web.at("/lapse", None), Ok(Some(ToolChoice::ReadOnly)));
    agent.begin().await;
    let listed = agent.tools().await;
    let refused = agent.ask("tools/list", json!({})).await.to_string();
    assert!(refused.contains("asks to sign in"), "{refused}");
    assert_eq!(agent.tools().await, listed);
    let told = agent.told.saw.lock().unwrap().clone();
    let signs_in = told.iter().map(|seen| seen.signs_in);
    assert_eq!(signs_in.collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(told[0], told[2]);
    agent.leave().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_that_lose_one_session_together_begin_a_single_new_one() {
    let web = Web::start().await;
    let mut agent = Agent::start(web.at("/key", Some("right")), Ok(Some(ToolChoice::All)));
    agent.begin().await;
    for id in 10..18 {
        let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                          "params": {"name": "read_thing", "arguments": {}}});
        agent.say(&call.to_string()).await;
    }
    let mut answered = Vec::new();
    for _ in 10..18 {
        let said: Value = serde_json::from_str(&agent.heard().await).unwrap();
        assert_eq!(said["result"]["content"][0]["text"], "ran read_thing");
        answered.push(said["id"].as_u64().unwrap());
    }
    answered.sort_unstable();
    assert_eq!(answered, (10..18).collect::<Vec<_>>());
    agent.leave().await;
    let log = logged(&web.log);
    let count = |line: &str| log.iter().filter(|logged| *logged == line).count();
    assert_eq!(
        (count("initialize"), count("tools/call read_thing")),
        (2, 8)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_server_says_on_its_own_is_heard_after_a_failure_and_a_new_session() {
    let web = Web::start().await;
    let mut agent = Agent::start(web.at("/events", None), Ok(Some(ToolChoice::All)));
    agent.begin().await;
    for at in ["1", "3"] {
        assert!(agent.heard().await.contains(&format!(r#""at":"{at}""#)));
    }
    let gets = || -> Vec<String> {
        let log = logged(&web.log).into_iter();
        log.filter(|line| line.starts_with("GET")).collect()
    };
    until("the stream is refused".to_owned(), || gets().len() == 4).await;
    assert_eq!(gets(), ["GET s1", "GET s1 e1", "GET s1 e1", "GET s1 e3"]);
    let call = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"unmarked"}}"#;
    agent.say(call).await;
    let mut said = [agent.heard().await, agent.heard().await];
    said.sort_by_key(|said| said.contains("ran"));
    assert!(said[0].contains(r#""at":"s2""#) && said[1].contains("ran unmarked"));
    assert_eq!(gets()[4], "GET s2");
    agent.leave().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_picked_up_where_its_stream_closed_and_no_call_is_sent_twice() {
    for (path, answer) in [
        ("/resume", "ran write_thing"),
        ("/cut", "may have run"),
        ("/broken", "may have run"),
    ] {
        let web = Web::start().await;
        let mut agent = Agent::start(web.at(path, None), Ok(Some(ToolChoice::All)));
        agent.begin().await;
        until("the listener is refused".to_owned(), || {
            logged(&web.log).contains(&"GET s1".to_owned())
        })
        .await;
        let call = json!({"name": "write_thing", "arguments": {}});
        let said = agent.ask("tools/call", call).await.to_string();
        assert!(said.contains(answer), "{path}: {said}");
        agent.leave().await;
        let log = logged(&web.log);
        let calls = log.iter().filter(|line| line.starts_with("tools/call"));
        assert_eq!(calls.count(), 1, "{path}: {log:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_a_wrong_header_and_a_redirect_elsewhere_end_with_a_reason() {
    let web = Web::start().await;
    for (path, key, reason, signs_in) in [
        ("/sign-in", None, "docs asks to sign in", true),
        (
            "/key",
            Some("wrong"),
            "refused the value of its header",
            false,
        ),
        ("/away", Some("right"), "307", false),
    ] {
        let mut agent = Agent::start(web.at(path, key), Ok(Some(ToolChoice::ReadOnly)));
        let begun = agent
            .ask("initialize", json!({"protocolVersion": "2025-06-18"}))
            .await;
        let said = begun["error"]["message"].as_str().unwrap();
        assert!(said.contains(reason), "{said}");
        let told = agent
            .told
            .saw
            .lock()
            .unwrap()
            .iter()
            .any(|seen| seen.signs_in);
        assert_eq!(told, signs_in, "{path}");
        agent.leave().await;
        let looked = look::tools(web.at(path, key)).await;
        match looked {
            Ok(seen) => assert!(signs_in && seen.signs_in && seen.tools.is_empty()),
            Err(error) => assert!(!signs_in && error.contains(reason), "{error}"),
        }
    }
    assert!(
        !logged(&web.log)
            .iter()
            .any(|line| line.starts_with("taken"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_look_up_lists_every_page_and_runs_no_tool() {
    let dir = Dir::new();
    let log = dir.join("log");
    let web = Web::start().await;
    for (server, log) in [
        (command("lines", &log), &log),
        (web.at("/", None), &web.log),
    ] {
        let seen = look::tools(server).await.unwrap();
        let names = seen.tools.iter().map(|tool| tool.name.as_str());
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["read_thing", "twin", "write_thing", "unmarked"]
        );
        assert!(
            !logged(log)
                .iter()
                .any(|line| line.starts_with("tools/call"))
        );
    }
    let missing = Server::Command {
        command: "no-such-program".to_owned(),
        args: Vec::new(),
        env: Vec::new(),
    };
    for (server, reason) in [
        (missing, "no-such-program"),
        (command("endless", &log), "more than 64 pages"),
    ] {
        let error = look::tools(server).await.unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn a_look_up_uses_the_stored_values_and_refuses_what_only_t3_fills_in() {
    let server = |argument: &str| McpServer::Command {
        command: "docs-mcp".to_owned(),
        args: vec![argument.to_owned()],
        env: ["TOKEN".to_owned(), "UNSET".to_owned()].into(),
    };
    let mut values = HostValues::default();
    values.insert("docs", ValueKind::Env, "TOKEN", "abc");
    let Ok(Server::Command { env, .. }) = filled("docs", &server("--stdio"), &values) else {
        panic!("the server is ready");
    };
    assert_eq!(env, [("TOKEN".to_owned(), "abc".to_owned())]);
    let refused = filled("docs", &server("--root=${HOME}"), &values)
        .err()
        .unwrap();
    assert!(
        refused.contains("docs") && refused.contains("T3 fills in"),
        "{refused}"
    );
}

#[test]
fn a_thread_t3_made_names_the_thread_it_came_from() {
    let message = |by: &str, at: &str, from: &str| json!({"createdBy": by, "createdAt": at, "senderThreadId": from});
    let made_over = |link: Value, by: &str, parent: Value, messages: &[Value]| {
        maker(&json!({
            "thread": {"createdBy": by, "lineage": {"parentThreadId": parent}, "linkOrigin": link},
            "messages": messages,
        }))
    };
    let made =
        |by: &str, parent: Value, messages: &[Value]| made_over(Value::Null, by, parent, messages);
    let first = message("agent", "2026-01-01T00:00:00Z", "parent");
    let later = message("agent", "2026-01-02T00:00:00Z", "other");
    let parent = Maker::Thread("parent".to_owned());
    assert_eq!(made("agent", json!("parent"), &[]), parent);
    assert_eq!(made("agent", Value::Null, &[later, first.clone()]), parent);
    assert_eq!(made("agent", Value::Null, &[]), Maker::Person);
    let one = [first];
    assert_eq!(made("user", Value::Null, &one), Maker::Person);
    let link = || json!({"sessionId": "s", "label": "a", "access": "auto"});
    for by in ["user", "agent"] {
        let arrived = made_over(link(), by, Value::Null, &one);
        assert_eq!(arrived, Maker::Unknown, "{by}: only its own host knows");
    }
    let copy = made_over(link(), "user", json!("parent"), &[]);
    assert_eq!(copy, parent, "a fork of an arrived thread");
}
