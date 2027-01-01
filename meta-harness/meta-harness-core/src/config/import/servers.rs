use std::collections::{BTreeMap, BTreeSet};

use serde::de::{self, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

use super::super::{proposal::unique, tools};
use super::{Change, MAX_ENTRIES, McpServer, Scan, doubtful};

const BAD: &str = "malformed or duplicate MCP fields";
const UNSUPPORTED: &str = "unsupported transport, settings or authentication";

#[derive(Deserialize)]
struct Entries<T>(
    #[serde(
        deserialize_with = "unique",
        bound(deserialize = "T: Deserialize<'de>")
    )]
    BTreeMap<String, T>,
);

struct Claude;
impl<'de> Visitor<'de> for Claude {
    type Value = BTreeMap<String, Box<RawValue>>;
    fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str("Claude configuration")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut servers = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == "mcpServers" {
                if servers.is_some() {
                    return Err(de::Error::duplicate_field("mcpServers"));
                }
                servers = Some(map.next_value::<Entries<Box<RawValue>>>()?.0);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(servers.unwrap_or_default())
    }
}

#[derive(Default)]
struct Fields {
    kind: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    url: Option<String>,
    env: Option<BTreeSet<String>>,
    headers: Option<BTreeSet<String>>,
}

impl Fields {
    fn claude(raw: &RawValue) -> Result<Self, &'static str> {
        let mut fields = Self::default();
        for (key, value) in serde_json::from_str::<Entries<Box<RawValue>>>(raw.get())
            .map_err(|_| BAD)?
            .0
        {
            let text = value.get();
            let string = || serde_json::from_str(text).map_err(|_| BAD);
            match key.as_str() {
                "type" => fields.kind = Some(string()?),
                "command" => fields.command = Some(string()?),
                "args" => fields.args = Some(serde_json::from_str(text).map_err(|_| BAD)?),
                "url" => fields.url = Some(string()?),
                "env" | "headers" => {
                    let names = serde_json::from_str::<Entries<String>>(text)
                        .map_err(|_| BAD)?
                        .0
                        .into_keys()
                        .collect();
                    if key == "env" {
                        fields.env = Some(names)
                    } else {
                        fields.headers = Some(names)
                    }
                }
                _ => return Err(UNSUPPORTED),
            }
        }
        Ok(fields)
    }

    fn codex(item: &toml_edit::Item) -> Result<Self, &'static str> {
        let mut fields = Self::default();
        for (key, value) in item.as_table_like().ok_or(BAD)?.iter() {
            let string = || value.as_str().map(str::to_owned).ok_or(BAD);
            let strings = || {
                value
                    .as_array()
                    .ok_or(BAD)?
                    .iter()
                    .map(|s| s.as_str().map(str::to_owned).ok_or(BAD))
                    .collect::<Result<Vec<_>, _>>()
            };
            match key {
                "command" => fields.command = Some(string()?),
                "args" => fields.args = Some(strings()?),
                "url" => fields.url = Some(string()?),
                "enabled" if value.as_bool() == Some(true) => (),
                "env_vars" | "env" | "http_headers" | "env_http_headers" => {
                    let names = if key == "env_vars" {
                        strings()?
                    } else {
                        value
                            .as_table_like()
                            .ok_or(BAD)?
                            .iter()
                            .map(|(k, v)| v.as_str().map(|_| k.to_owned()).ok_or(BAD))
                            .collect::<Result<_, _>>()?
                    };
                    let keys = if key.ends_with("headers") {
                        &mut fields.headers
                    } else {
                        &mut fields.env
                    };
                    let set = keys.get_or_insert_with(BTreeSet::new);
                    for name in names {
                        if !set.insert(name) {
                            return Err(BAD);
                        }
                    }
                }
                _ => return Err(UNSUPPORTED),
            }
        }
        Ok(fields)
    }

    fn server(self) -> Result<McpServer, String> {
        let Self {
            kind,
            command,
            args,
            url,
            env,
            headers,
        } = self;
        let names = |keys: Option<BTreeSet<String>>| {
            let keys = keys.unwrap_or_default();
            let mut seen = BTreeSet::new();
            if keys
                .iter()
                .any(|k| super::encoded(k) || !seen.insert(k.to_ascii_lowercase()))
            {
                Err("ambiguous or doubtful key")
            } else {
                Ok(keys)
            }
        };
        match (kind.as_deref(), command, args, url, env, headers) {
            (None | Some("stdio"), Some(command), args, None, env, None) => {
                let args = args.unwrap_or_default();
                if !command
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
                    || doubtful(&command)
                    || command.starts_with('-')
                    || command.contains("..")
                {
                    return Err("doubtful command".into());
                }
                let server = McpServer::Command {
                    command,
                    args,
                    env: names(env)?,
                };
                let package = super::super::versions::package_argument(&server);
                let McpServer::Command { args, .. } = &server else {
                    unreachable!()
                };
                for (i, arg) in args.iter().enumerate() {
                    let flag = arg.strip_prefix("--").is_some_and(|name| {
                        name.split('-').all(|part| {
                            !part.is_empty()
                                && !matches!(
                                    part,
                                    "pass" | "passphrase" | "auth" | "key" | "header" | "headers"
                                )
                                && part.bytes().all(|b| b.is_ascii_lowercase())
                        })
                    });
                    if doubtful(arg) || !(package == Some(i) || arg == "-y" || flag) {
                        return Err(format!(
                            "argument {} may contain a secret or unsupported syntax",
                            i + 1
                        ));
                    }
                }
                Ok(server)
            }
            (None | Some("http"), None, None, Some(url), None, headers) => {
                if doubtful(&url)
                    || url.contains(['@', '?', '#', '%', '\\', '$'])
                    || url.contains(char::is_whitespace)
                    || reqwest::Url::parse(&url).is_err()
                {
                    return Err("doubtful URL".into());
                }
                Ok(McpServer::Url {
                    url,
                    headers: names(headers)?,
                })
            }
            _ => Err(UNSUPPORTED.into()),
        }
    }
}

impl Scan {
    pub(super) fn servers(&mut self, source: &str, text: &str) -> Result<(), &'static str> {
        let mut add = |index: usize, name: &str, fields: Result<Fields, &str>| {
            let location = format!("{source}, server {}", index + 1);
            let result = fields
                .map_err(str::to_owned)
                .and_then(Fields::server)
                .and_then(|server| {
                    if doubtful(name) || tools::refusal(name, &server).is_some() {
                        return Err("unsupported or doubtful server name".into());
                    }
                    Ok(Change::McpServer {
                        name: name.into(),
                        server: Some(server),
                    })
                });
            self.record(location, result);
        };
        if source.ends_with(".json") {
            let mut de = serde_json::Deserializer::from_str(text);
            let servers = de.deserialize_map(Claude).map_err(|_| BAD)?;
            de.end().map_err(|_| BAD)?;
            if servers.len() > MAX_ENTRIES {
                return Err("too many servers");
            }
            for (i, (name, raw)) in servers.into_iter().enumerate() {
                add(i, &name, Fields::claude(&raw));
            }
        } else {
            let doc = toml_edit::Document::parse(text).map_err(|_| BAD)?;
            if let Some(item) = doc.get("mcp_servers") {
                let servers = item.as_table_like().ok_or(BAD)?;
                if servers.len() > MAX_ENTRIES {
                    return Err("too many servers");
                }
                for (i, (name, item)) in servers.iter().enumerate() {
                    add(i, name, Fields::codex(item));
                }
            }
        }
        Ok(())
    }
}
