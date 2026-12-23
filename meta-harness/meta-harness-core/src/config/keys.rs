use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::McpServer;

const KEYS_ONLY: &str = "env and headers are objects of names, each set to null. Values stay on each agent host; a person sets them there with meta config mcp set-env or set-header.";

const VALUE_STAYS: &str = "A value under env or headers stays on each agent host: write null here; a person sets it there with meta config mcp set-env or set-header.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct McpFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<Keys>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    headers: Option<Keys>,
}

pub(crate) struct McpObject(McpFile);

impl<'de> Deserialize<'de> for McpObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;
        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = McpFile;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<McpFile, A::Error> {
                McpFile::deserialize(MapAccessDeserializer::new(map))
            }
        }
        deserializer.deserialize_map(ObjectVisitor).map(Self)
    }
}

impl TryFrom<McpObject> for McpServer {
    type Error = &'static str;

    fn try_from(McpObject(file): McpObject) -> Result<Self, Self::Error> {
        match file {
            McpFile {
                command: Some(command),
                args,
                env,
                url: None,
                headers: None,
            } => Ok(Self::Command {
                command,
                args: args.unwrap_or_default(),
                env: env.map(|keys| keys.0).unwrap_or_default(),
            }),
            McpFile {
                command: None,
                args: None,
                env: None,
                url: Some(url),
                headers,
            } => Ok(Self::Url {
                url,
                headers: headers.map(|keys| keys.0).unwrap_or_default(),
            }),
            _ => Err(
                "An MCP server is either {\"command\", \"args\", \"env\"} or {\"url\", \"headers\"}.",
            ),
        }
    }
}

impl From<McpServer> for McpFile {
    fn from(server: McpServer) -> Self {
        match server {
            McpServer::Command { command, args, env } => Self {
                command: Some(command),
                args: Some(args),
                env: Some(Keys(env)),
                url: None,
                headers: None,
            },
            McpServer::Url { url, headers } => Self {
                command: None,
                args: None,
                env: None,
                url: Some(url),
                headers: Some(Keys(headers)),
            },
        }
    }
}

struct Keys(BTreeSet<String>);

impl Serialize for Keys {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|key| (key, ())))
    }
}

impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Object(values) if values.values().all(Value::is_null) => {
                Ok(Self(values.into_iter().map(|(key, _)| key).collect()))
            }
            Value::Object(_) => Err(de::Error::custom(VALUE_STAYS)),
            _ => Err(de::Error::custom(KEYS_ONLY)),
        }
    }
}
