use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader};

use crate::config::tools::filled;
use crate::config::{HostValues, ServerTools, ToolChoice, server_tools};
use crate::{McpServer, ValueKind, remote};

mod command;
mod filter;
pub(crate) mod look;
mod url;

use filter::{Filter, Step};

pub const COMMAND: &str = "mcp-relay";

pub const THREAD: &str = "T3CODE_THREAD_ID";

const HEADER: &str = "META_HARNESS_HEADER_";

pub(super) const GIVEN: &str = "META_HARNESS_SERVER";

const ANSWER: Duration = Duration::from_secs(5);

#[derive(Debug, Default, Clone)]
pub(crate) struct Relay {
    pub program: PathBuf,
    pub home: PathBuf,
}

impl Relay {
    pub(crate) fn transport(&self, name: &str, server: &McpServer, values: &HostValues) -> Value {
        let mut args = vec![
            COMMAND.to_owned(),
            self.home.to_string_lossy().into_owned(),
            name.to_owned(),
        ];
        let mut env = match server {
            McpServer::Command {
                command,
                args: rest,
                env,
            } => {
                args.extend(["--".to_owned(), command.trim().to_owned()]);
                args.extend(rest.iter().cloned());
                filled(name, ValueKind::Env, env, values)
            }
            McpServer::Url { url, headers } => {
                args.extend(["--url".to_owned(), url.trim().to_owned()]);
                let mut env = filled(name, ValueKind::Header, headers, values);
                for (at, header) in env.iter_mut().enumerate() {
                    args.extend(header["name"].as_str().map(str::to_owned));
                    header["name"] = json!(format!("{HEADER}{at}"));
                }
                env
            }
        };
        let given = server_tools::given(name, server, values);
        env.push(json!({"name": GIVEN, "value": given, "sensitive": true}));
        json!({"type": "stdio", "command": self.program.to_string_lossy(), "args": args, "env": env})
    }
}

pub(crate) enum Server {
    Command {
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    Url {
        url: String,
        headers: Vec<(String, String)>,
    },
}

impl Server {
    fn start(self, quiet: bool) -> Result<Link, String> {
        match self {
            Self::Command { command, args, env } => command::start(&command, &args, env, quiet),
            Self::Url { url, headers } => url::start(&url, headers),
        }
    }
}

enum Said {
    Message(String),
    SignIn(Option<Value>),
}

struct Link {
    to: tokio::sync::mpsc::UnboundedSender<Value>,
    from: tokio::sync::mpsc::Receiver<Said>,
    end: Ending,
}

enum Ending {
    Command(Box<command::Child>),
    Url(url::Session),
}

impl Link {
    async fn end(self, now: bool) {
        drop(self.to);
        match self.end {
            Ending::Command(child) => child.end(now).await,
            Ending::Url(session) => session.end().await,
        }
    }
}

pub(crate) trait Choices {
    fn choice(&self) -> impl Future<Output = Result<Option<ToolChoice>, String>> + Send;
    fn saw(&self, tools: ServerTools) -> impl Future<Output = ()> + Send;
}

struct Asking {
    home: PathBuf,
    host: tokio::sync::OnceCell<remote::Host>,
    server: String,
    given: String,
    thread: Option<String>,
}

impl Asking {
    async fn of(home: &Path, server: &str) -> Self {
        let thread = std::env::var(THREAD).ok().filter(|id| !id.is_empty());
        let host = match &thread {
            Some(_) => connect(home).await,
            None => None,
        };
        Self {
            home: home.to_owned(),
            host: tokio::sync::OnceCell::new_with(host),
            server: server.to_owned(),
            given: std::env::var(GIVEN).unwrap_or_default(),
            thread,
        }
    }
}

async fn connect(home: &Path) -> Option<remote::Host> {
    for wait in [50, 200, 800] {
        let connected = tokio::time::timeout(ANSWER, remote::Host::connect(home, "relay")).await;
        match connected {
            Ok(Ok(host)) => return Some(host),
            Ok(Err(error)) => eprintln!("meta: {error}"),
            Err(_) => eprintln!("meta: Meta-Harness did not answer in time."),
        }
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
    None
}

impl Choices for Asking {
    async fn choice(&self) -> Result<Option<ToolChoice>, String> {
        let Some(thread) = &self.thread else {
            return Ok(None);
        };
        let ask = async {
            let host = self
                .host
                .get_or_try_init(|| remote::Host::connect(&self.home, "relay"))
                .await?;
            host.tool_choice(&self.server, thread).await
        };
        tokio::time::timeout(ANSWER, ask)
            .await
            .map_err(|_| "Meta-Harness did not answer in time.".to_owned())?
    }

    async fn saw(&self, tools: ServerTools) {
        if let Some(host) = self.host.get() {
            let told = host.saw_tools(&self.server, &self.given, tools);
            if let Ok(Err(error)) = tokio::time::timeout(ANSWER, told).await {
                eprintln!("meta: {error}");
            }
        }
    }
}

pub async fn run(
    args: &[&str],
    agent: impl AsyncRead + Unpin,
    out: impl AsyncWrite + Unpin,
    stopped: impl Future<Output = ()>,
) -> Result<(), String> {
    let (home, name, server) = match args {
        [home, name, "--", command, rest @ ..] => {
            let server = Server::Command {
                command: (*command).to_owned(),
                args: rest.iter().map(|arg| (*arg).to_owned()).collect(),
                env: Vec::new(),
            };
            (home, name, server)
        }
        [home, name, "--url", url, headers @ ..] => {
            let value = |at| std::env::var(format!("{HEADER}{at}")).unwrap_or_default();
            let headers = headers.iter().enumerate();
            let server = Server::Url {
                url: (*url).to_owned(),
                headers: headers
                    .map(|(at, name)| ((*name).to_owned(), value(at)))
                    .collect(),
            };
            (home, name, server)
        }
        _ => return Err("the relay needs a home folder, a server name and a server".to_owned()),
    };
    let choices = Asking::of(Path::new(home), name).await;
    serve(BufReader::new(agent), out, name, server, &choices, stopped).await
}

pub(crate) async fn serve(
    agent: impl AsyncBufRead + Unpin,
    mut out: impl AsyncWrite + Unpin,
    name: &str,
    server: Server,
    choices: &impl Choices,
    stopped: impl Future<Output = ()>,
) -> Result<(), String> {
    let mut filter = Filter::new(name, server, choices).await?;
    let mut lines = Lines::of(agent);
    let mut stopped = std::pin::pin!(stopped);
    let ended = loop {
        let step = tokio::select! {
            line = lines.next() => match line {
                Ok(Some(line)) => filter.asked(&line, choices).await,
                Ok(None) => break Ok(false),
                Err(error) => break Err(error),
            },
            said = heard(&mut filter.link) => match said {
                Some(Said::Message(text)) => filter.answered(&text, choices).await,
                Some(Said::SignIn(id)) => filter.refused_sign_in(id, choices).await,
                None => break Ok(false),
            },
            () = &mut stopped => break Ok(true),
        };
        match step {
            Step::Send(message) => {
                if let Some(link) = &filter.link {
                    let _ = link.to.send(message);
                }
            }
            Step::Answer(mut text) => {
                text.push('\n');
                let written = async {
                    out.write_all(text.as_bytes()).await?;
                    out.flush().await
                };
                if written.await.is_err() {
                    break Ok(false);
                }
            }
            Step::Nothing => {}
        }
    };
    if let Some(link) = filter.link {
        link.end(ended == Ok(true)).await;
    }
    ended.map(drop)
}

fn refused(answer: &Value) -> Option<String> {
    let reason = answer["error"]["message"].as_str()?;
    let reason = crate::visible_name(&crate::util::collapse(reason));
    Some(crate::util::clamp(&reason, 200))
}

async fn heard(link: &mut Option<Link>) -> Option<Said> {
    match link {
        Some(link) => tokio::select! {
            biased;
            said = link.from.recv() => said,
            () = link.to.closed() => None,
        },
        None => std::future::pending().await,
    }
}

struct Lines<R> {
    from: R,
    line: Vec<u8>,
}

impl<R: AsyncBufRead + Unpin> Lines<R> {
    fn of(from: R) -> Self {
        Self {
            from,
            line: Vec::new(),
        }
    }

    async fn next(&mut self) -> Result<Option<String>, String> {
        use tokio::io::AsyncBufReadExt as _;
        loop {
            let (used, ended) = {
                let Ok(ready) = self.from.fill_buf().await else {
                    return Ok(None);
                };
                if ready.is_empty() {
                    return Ok(None);
                }
                let end = ready.iter().position(|byte| *byte == b'\n');
                let part = &ready[..end.unwrap_or(ready.len())];
                if self.line.len() + part.len() > crate::api::MAX_MESSAGE_BYTES {
                    return Err(TOO_LARGE.to_owned());
                }
                self.line.extend_from_slice(part);
                (end.map_or(ready.len(), |end| end + 1), end.is_some())
            };
            self.from.consume(used);
            if ended {
                let line = std::mem::take(&mut self.line);
                return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
            }
        }
    }
}

const TOO_LARGE: &str = "A message of the MCP server or its agent is larger than the limit.";
