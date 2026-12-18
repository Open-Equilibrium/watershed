use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::McpServer;

const KEYS_ONLY: &str = "env and headers are objects of names, each set to null: values stay on each agent host, set with meta config mcp set-env or set-header.";

const VALUE_STAYS: &str = "A value under env or headers stays on each agent host: write null here and set it there with meta config mcp set-env or set-header.";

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

impl TryFrom<McpFile> for McpServer {
    type Error = &'static str;

    fn try_from(file: McpFile) -> Result<Self, Self::Error> {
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
        struct KeysVisitor;
        impl<'de> Visitor<'de> for KeysVisitor {
            type Value = Keys;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object of names, each set to null")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
                let mut keys = BTreeSet::new();
                while let Some((key, Placeholder)) = map.next_entry::<String, Placeholder>()? {
                    keys.insert(key);
                }
                Ok(Keys(keys))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Keys, E> {
                Err(E::custom(KEYS_ONLY))
            }

            fn visit_bytes<E: de::Error>(self, _: &[u8]) -> Result<Keys, E> {
                Err(E::custom(KEYS_ONLY))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Keys, E> {
                Err(E::custom(KEYS_ONLY))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Keys, E> {
                Err(E::custom(KEYS_ONLY))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Keys, E> {
                Err(E::custom(KEYS_ONLY))
            }
        }
        deserializer.deserialize_any(KeysVisitor)
    }
}

struct Placeholder;

impl<'de> Deserialize<'de> for Placeholder {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(PlaceholderVisitor)
    }
}

struct PlaceholderVisitor;

fn refused<E: de::Error>() -> Result<Placeholder, E> {
    Err(E::custom(VALUE_STAYS))
}

impl<'de> Visitor<'de> for PlaceholderVisitor {
    type Value = Placeholder;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("null")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Placeholder, E> {
        Ok(Placeholder)
    }

    fn visit_none<E: de::Error>(self) -> Result<Placeholder, E> {
        Ok(Placeholder)
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_i128<E: de::Error>(self, _: i128) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_u128<E: de::Error>(self, _: u128) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_char<E: de::Error>(self, _: char) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_bytes<E: de::Error>(self, _: &[u8]) -> Result<Placeholder, E> {
        refused()
    }

    fn visit_some<D: Deserializer<'de>>(self, _: D) -> Result<Placeholder, D::Error> {
        refused()
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(self, _: D) -> Result<Placeholder, D::Error> {
        refused()
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<Placeholder, A::Error> {
        refused()
    }

    fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<Placeholder, A::Error> {
        refused()
    }
}
