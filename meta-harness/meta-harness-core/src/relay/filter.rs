use std::collections::HashMap;

use serde_json::value::RawValue;
use serde_json::{Value, json};

use super::{ANSWER, Choices, Link, Server, look};
use crate::config::{ServerTools, ToolChoice};

const REFUSED: i64 = -32000;
const NOT_JSON: i64 = -32700;
const NOT_ONE_MESSAGE: i64 = -32600;
const NO_METHOD: i64 = -32601;

pub(super) enum Step {
    Send(Value),
    Answer(String),
    Nothing,
}

pub(super) struct Filter {
    server: String,
    pub(super) link: Option<Link>,
    waiting: Option<Server>,
    hello: Option<Value>,
    lists: HashMap<String, bool>,
    seen: ServerTools,
    told: Option<ServerTools>,
}

#[derive(serde::Deserialize)]
struct Listed {
    result: Page,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Page {
    tools: Vec<Box<RawValue>>,
    #[serde(flatten)]
    rest: serde_json::Map<String, Value>,
}

fn answer(id: &Value, result: &Value) -> Step {
    Step::Answer(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())
}

fn error(id: &Value, code: i64, message: &str) -> Step {
    let error = json!({"code": code, "message": message});
    Step::Answer(json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string())
}

impl Filter {
    pub(super) async fn new(
        name: &str,
        server: Server,
        choices: &impl Choices,
    ) -> Result<Self, String> {
        let (link, waiting) = match choices.choice().await {
            Ok(Some(_)) => (Some(server.start(false)?), None),
            Ok(None) => (None, None),
            Err(_) => (None, Some(server)),
        };
        Ok(Self {
            server: name.to_owned(),
            link,
            waiting,
            hello: None,
            lists: HashMap::new(),
            seen: ServerTools::default(),
            told: None,
        })
    }

    async fn resume(&mut self, message: &Value, choices: &impl Choices) -> Option<Step> {
        let id = message.get("id")?;
        self.hello.as_ref()?;
        let choice = choices.choice().await;
        if !matches!(choice, Ok(Some(_))) {
            if choice.is_ok() {
                self.waiting = None;
                self.hello = None;
            }
            return if message["method"] == "tools/call" {
                self.refusal(message, choice)
            } else {
                Some(answer(id, &json!({"tools": []})))
            };
        }
        let hello = self.hello.take()?;
        let failed = || error(id, REFUSED, "The MCP server could not start.");
        let Ok(mut link) = self.waiting.take()?.start(false) else {
            return Some(failed());
        };
        let version = hello["protocolVersion"].clone();
        let begun = tokio::time::timeout(ANSWER, look::initialize(&mut link, hello)).await;
        match begun {
            Ok(Ok(Some(reply)))
                if version.is_string()
                    && reply["protocolVersion"] == version
                    && look::initialized(&link).is_ok() =>
            {
                self.link = Some(link);
                None
            }
            other => {
                link.end(true).await;
                Some(if matches!(other, Ok(Ok(None))) {
                    self.refused_sign_in(Some(id.clone()), choices).await
                } else {
                    failed()
                })
            }
        }
    }

    pub(super) async fn asked(&mut self, line: &str, choices: &impl Choices) -> Step {
        if line.trim().is_empty() {
            return Step::Nothing;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return error(&Value::Null, NOT_JSON, "This is no JSON message.");
        };
        if !message.is_object() {
            let reason = "Meta-Harness takes one message at a time.";
            return error(&Value::Null, NOT_ONE_MESSAGE, reason);
        }
        let id = message.get("id").cloned();
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        if matches!(method.as_str(), "tools/list" | "tools/call")
            && let Some(step) = self.resume(&message, choices).await
        {
            return step;
        }
        match (method.as_str(), id) {
            ("tools/call", None) => Step::Nothing,
            ("tools/call", Some(_)) => self
                .refusal(&message, choices.choice().await)
                .unwrap_or(Step::Send(message)),
            (_, id) if self.link.is_none() => self.alone(&method, id, &message),
            ("tools/list", Some(id)) => {
                let first = message["params"]["cursor"].is_null();
                self.lists.insert(id.to_string(), first);
                Step::Send(message)
            }
            (method, Some(id)) if method == "server/discover" || method.starts_with("tools/") => {
                error(&id, NO_METHOD, "Method not found")
            }
            (method, None) if method.starts_with("tools/") => Step::Nothing,
            _ => Step::Send(message),
        }
    }

    fn alone(&mut self, method: &str, id: Option<Value>, message: &Value) -> Step {
        let Some(id) = id else {
            return Step::Nothing;
        };
        match method {
            "initialize" => {
                if self.waiting.is_some() {
                    self.hello = Some(message["params"].clone());
                }
                let result = json!({
                    "protocolVersion": message["params"]["protocolVersion"],
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": self.server, "version": env!("CARGO_PKG_VERSION")},
                });
                answer(&id, &result)
            }
            "tools/list" => answer(&id, &json!({"tools": []})),
            "ping" => answer(&id, &json!({})),
            _ => error(&id, NO_METHOD, "Method not found"),
        }
    }

    fn refusal(&self, message: &Value, choice: Result<Option<ToolChoice>, String>) -> Option<Step> {
        let server = &self.server;
        let name = message["params"]["name"].as_str().unwrap_or_default();
        let tool = crate::util::clamp(&crate::visible_name(name), 128);
        let reason = match choice {
            Err(_) => format!(
                "Meta-Harness refused {tool} because it could not read which tools of {server} \
                 this thread may use."
            ),
            Ok(None) => {
                format!("Meta-Harness refused {tool} because {server} is off for this thread.")
            }
            Ok(Some(_)) if self.link.is_none() => format!(
                "Meta-Harness refused {tool} because {server} was off when this session began; \
                 it is there from the next session on."
            ),
            Ok(Some(choice)) if choice.gives(name, self.seen.reads(name)) => return None,
            Ok(Some(_)) => format!(
                "Meta-Harness refused {tool} because this thread's capability set does not \
                 include it; the list of tools can be older than the set."
            ),
        };
        let content = json!([{"type": "text", "text": reason}]);
        Some(answer(
            &message["id"],
            &json!({"content": content, "isError": true}),
        ))
    }

    pub(super) async fn answered(&mut self, text: &str, choices: &impl Choices) -> Step {
        let Ok(message) = serde_json::from_str::<Value>(text) else {
            return Step::Nothing;
        };
        let answers = message.get("method").is_none();
        let id = message.get("id").filter(|_| answers);
        let first = id.and_then(|id| Some((id, self.lists.remove(&id.to_string())?)));
        let Some((id, first)) = first else {
            return Step::Answer(one_line(text));
        };
        if !message["result"]["tools"].is_array() {
            return Step::Answer(one_line(text));
        }
        match serde_json::from_str(text) {
            Ok(Listed { result }) => self.listed(id, result, first, choices).await,
            Err(_) => answer(id, &json!({"tools": []})),
        }
    }

    async fn listed(
        &mut self,
        id: &Value,
        mut page: Page,
        first: bool,
        choices: &impl Choices,
    ) -> Step {
        if first {
            self.seen = ServerTools::default();
        }
        let tools: Vec<Value> = page
            .tools
            .iter()
            .map(|tool| serde_json::from_str(tool.get()).unwrap_or_default())
            .collect();
        for tool in &tools {
            self.seen.add(tool);
        }
        let choice = choices.choice().await.ok().flatten();
        let mut gives = tools
            .iter()
            .map(|tool| match (&choice, tool["name"].as_str()) {
                (Some(ToolChoice::All), _) => true,
                (Some(choice), Some(name)) => choice.gives(name, self.seen.reads(name)),
                _ => false,
            });
        page.tools.retain(|_| gives.next() == Some(true));
        let last = page.rest.get("nextCursor").is_none_or(Value::is_null);
        if last && self.told.as_ref() != Some(&self.seen) {
            self.told = Some(self.seen.clone());
            choices.saw(self.seen.clone()).await;
        }
        let page = serde_json::value::to_raw_value(&page).expect("a page serializes");
        let text = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{page}}}"#);
        Step::Answer(one_line(&text))
    }

    pub(super) async fn refused_sign_in(
        &mut self,
        id: Option<Value>,
        choices: &impl Choices,
    ) -> Step {
        self.told = None;
        choices.saw(ServerTools::asking_to_sign_in()).await;
        let reason = format!(
            "{} asks to sign in, so Meta-Harness cannot limit its tools; give the thread a \
             capability set with all its tools.",
            self.server
        );
        id.map_or(Step::Nothing, |id| error(&id, REFUSED, &reason))
    }
}

fn one_line(text: &str) -> String {
    text.trim().replace(['\n', '\r'], " ")
}
