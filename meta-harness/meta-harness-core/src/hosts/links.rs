use std::path::PathBuf;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{
    Access, ClientInfo, fitted, held_t3_labels, own_session_label, paired, pin_t3_label, printable,
    random, revoke,
};
use crate::api::T3Pairing;
use crate::database::Database;
use crate::store::Store;
use crate::util::{TIMEOUT, hex};
use crate::{remote, t3};

#[derive(Clone)]
pub(crate) struct LinkedHost {
    pub(crate) name: String,
    pub(crate) address: String,
    pub(crate) token: String,
    pub(crate) access: Access,
    pub(crate) environment: String,
    pub(crate) client: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkedHostInfo {
    pub name: String,
    pub client: String,
    pub address: String,
    pub access: Access,
    pub environment: String,
    pub reachable: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HostList {
    pub hosts: Vec<LinkedHostInfo>,
    pub clients: Vec<ClientInfo>,
}

const LINKED_HOST_COLUMNS: &str = "name, address, token, access, environment, client";

fn linked_host(row: &rusqlite::Row) -> rusqlite::Result<Result<LinkedHost, String>> {
    let access: String = row.get(3)?;
    let Some(access) = Access::of(&access) else {
        return Ok(Err(
            "The Meta-Harness store holds an unknown access level.".to_owned()
        ));
    };
    Ok(Ok(LinkedHost {
        name: row.get(0)?,
        address: row.get(1)?,
        token: row.get(2)?,
        access,
        environment: row.get(4)?,
        client: row.get(5)?,
    }))
}

fn linked(db: &Connection) -> Result<Vec<LinkedHost>, String> {
    let sql = format!("SELECT {LINKED_HOST_COLUMNS} FROM host_link ORDER BY name");
    db.all(&sql, [], linked_host)?
}

fn linked_by(db: &Connection, column: &str, value: &str) -> Result<Option<LinkedHost>, String> {
    let sql = format!("SELECT {LINKED_HOST_COLUMNS} FROM host_link WHERE {column} = ?1");
    db.found(&sql, [value], linked_host)?.transpose()
}

pub(crate) fn linked_environment(
    db: &Connection,
    environment: &str,
) -> Result<Option<LinkedHost>, String> {
    linked_by(db, "environment", environment)
}

fn insert_linked_host(db: &Connection, host: &LinkedHost) -> Result<(), String> {
    db.run(
        &format!("INSERT INTO host_link ({LINKED_HOST_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"),
        params![
            host.name,
            host.address,
            host.token,
            host.access.word(),
            host.environment,
            host.client
        ],
    )
}

fn pairing_name(host: &str) -> String {
    format!("{}-{}", fitted(host, 59, 95), hex(&random::<2>()))
}

pub(crate) struct Links {
    name: String,
    t3: t3::Cli,
    serial: tokio::sync::Mutex<()>,
    pairing: tokio::sync::Semaphore,
}

impl Links {
    pub(crate) fn new(name: String, t3: &t3::Verified, t3_home: PathBuf) -> Self {
        Self {
            name,
            t3: t3::Cli::new(t3.clone(), t3_home),
            serial: tokio::sync::Mutex::default(),
            pairing: tokio::sync::Semaphore::new(1),
        }
    }

    pub(crate) async fn add(
        &self,
        store: &Store,
        address: &str,
        code: &str,
        access: Option<Access>,
        environment_label: &str,
    ) -> Result<(String, Access), String> {
        remote::check_address(address)?;
        let _serial = self.serial.lock().await;
        if let Some(name) = linked_by(&store.db(), "address", address)?.map(|host| host.name) {
            return Err(format!(
                "{address} is linked already, as {name}; \"meta host remove {name}\" unlinks it first."
            ));
        }
        let client = pairing_name(&self.name);
        let paired = remote::pair(address, code, &client).await?;
        let name = printable(&paired.name);
        if linked_by(&store.db(), "name", &name)?.is_some() {
            return Err(format!(
                "A host named {name} is linked already; \"meta host remove {name}\" unlinks it \
                 first. The pairing just made stays until \"meta host revoke {client}\" runs on \
                 the new host."
            ));
        }
        let access = match access {
            Some(asked) if asked > paired.access => {
                return Err(format!(
                    "{name} invited this host at {}; ask for that or less. The pairing it made \
                     stays until \"meta host revoke {client}\" runs on {name}.",
                    paired.access.word()
                ));
            }
            Some(asked) => asked,
            None => paired.access,
        };
        let mut host = LinkedHost {
            name: name.clone(),
            address: address.to_owned(),
            token: paired.token.to_string(),
            access,
            environment: String::new(),
            client: client.clone(),
        };
        match self.link_t3(&mut host, environment_label).await {
            Ok(()) => {
                insert_linked_host(&store.db(), &host)?;
                Ok((name, access))
            }
            Err(error) => Err(format!(
                "{error} The other host, {name}, may keep a paired entry for this host; \
                 \"meta host revoke {client}\" there removes it."
            )),
        }
    }

    pub(crate) async fn remove(&self, store: &Store, name: &str) -> Result<String, String> {
        let _serial = self.serial.lock().await;
        let host = linked_by(&store.db(), "name", name)?
            .ok_or_else(|| format!("There is no linked host named {name}."))?;
        let listed = self.t3.links().await?;
        if listed
            .iter()
            .any(|link| link.environment_id == host.environment)
        {
            self.t3.unlink(&host.environment).await?;
        }
        store
            .db()
            .run("DELETE FROM host_link WHERE name = ?1", [name])?;
        Ok(host.client)
    }

    pub(crate) async fn revoke(
        &self,
        store: &Store,
        name: &str,
        client: &t3::Client,
    ) -> Result<bool, String> {
        let _slot = self
            .pairing
            .acquire()
            .await
            .expect("the pairing slot is never closed");
        if !super::pairing::clients(&store.db())?
            .iter()
            .any(|client| client.name == name)
        {
            return Ok(false);
        }
        let kept = held_t3_labels(&store.db(), name)?;
        self.end_pairing_codes(store, client).await?;
        self.end_unkept_sessions(&kept).await?;
        revoke(&store.db(), name)
    }

    async fn end_pairing_codes(&self, store: &Store, client: &t3::Client) -> Result<(), String> {
        let mut ids: Vec<String> = store.db().all(
            "SELECT substr(key, length('t3-code:') + 1) FROM setting WHERE key GLOB 't3-code:*'",
            [],
            |row| row.get(0),
        )?;
        for code in self.t3.pairing_codes().await? {
            if code.label.as_deref() == Some(t3::LINK_PAIRING_LABEL) {
                ids.push(code.id);
            }
        }
        for id in ids {
            client
                .http
                .post("/api/auth/pairing-links/revoke", &json!({"id":id}))
                .await?;
        }
        store
            .db()
            .run("DELETE FROM setting WHERE key GLOB 't3-code:*'", [])
    }

    async fn end_unkept_sessions(&self, kept: &[String]) -> Result<(), String> {
        for session in self.t3.sessions().await? {
            let kept_session = session
                .client
                .label
                .as_deref()
                .is_some_and(|label| kept.iter().any(|kept| kept == label));
            let legacy = session.subject == "one-time-token"
                && session.client.label.as_deref() == Some(t3::LINK_PAIRING_LABEL);
            if legacy || session.subject == "mcp-client" && !kept_session {
                self.t3.end_session(&session.id).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn holds_session(
        &self,
        store: &Store,
        client: &str,
        session: &str,
    ) -> Result<bool, String> {
        let Some(label) = own_session_label(&store.db(), client)? else {
            return Ok(false);
        };
        let listed = self.t3.sessions().await?;
        Ok(listed.iter().any(|listed| {
            listed.id == session
                && listed.subject == "mcp-client"
                && listed.client.label.as_ref() == Some(&label)
        }))
    }

    pub(crate) async fn list(&self, store: &Store) -> Result<HostList, String> {
        let listed = self.t3.links().await?;
        let hosts = linked(&store.db())?
            .into_iter()
            .map(|host| LinkedHostInfo {
                reachable: listed.iter().any(|link| {
                    link.environment_id == host.environment && link.status == "reachable"
                }),
                client: host.client,
                name: host.name,
                address: host.address,
                access: host.access,
                environment: host.environment,
            })
            .collect();
        Ok(HostList {
            hosts,
            clients: super::pairing::clients(&store.db())?,
        })
    }

    pub(crate) async fn pairing_code(
        &self,
        store: &Store,
        host: Option<(&str, i64)>,
        label: &str,
        access: Access,
        url: String,
        local: &crate::Host,
    ) -> Result<T3Pairing, String> {
        let environment = local.environment_id().await?;
        let _slot = self.pairing.try_acquire().map_err(|_| {
            "Another pairing code is still being made; try again in a moment.".to_owned()
        })?;
        let (label, access) = match host {
            Some((client, since)) => {
                let db = store.db();
                let cap = paired(&db, client, since)?;
                (pin_t3_label(&db, client, label)?, access.min(cap))
            }
            None => (label.to_owned(), access),
        };
        let request =
            json!({"purpose":"peer-link", "access":access, "label":t3::LINK_PAIRING_LABEL});
        let issued = local
            .client
            .http
            .post("/api/auth/pairing-token", &request)
            .await?;
        let invalid = "T3 did not issue a peer link at the requested access level. Update T3.";
        if issued["purpose"] != "peer-link" || issued["access"] != access.word() {
            return Err(invalid.to_owned());
        }
        let id = issued["id"].as_str().ok_or(invalid)?;
        let expires = issued["expiresAt"]
            .as_str()
            .and_then(crate::util::rfc3339_millis)
            .ok_or(invalid)?;
        let code = issued["credential"].as_str().ok_or(invalid)?;
        let db = store.db();
        db.run(
            "DELETE FROM setting WHERE key GLOB 't3-code:*' AND CAST(value AS INTEGER) <= ?1",
            [crate::store::sql(crate::store::now_ms())],
        )?;
        db.run(
            "INSERT INTO setting (key, value) VALUES ('t3-code:' || ?1, ?2)",
            params![id, expires],
        )?;
        Ok(T3Pairing {
            url,
            code: code.to_owned().into(),
            environment,
            label,
            access,
        })
    }

    async fn link_t3(&self, host: &mut LinkedHost, environment_label: &str) -> Result<(), String> {
        let other = tokio::time::timeout(TIMEOUT, async {
            let other = remote::Host::connect_to(&host.address, &host.token, &self.name).await?;
            other.t3_pairing(environment_label, host.access).await
        })
        .await
        .map_err(|_| format!("{} did not answer in time.", host.name))??;
        check_link(&host.address, &other.url)?;
        if other.access != host.access {
            return Err(
                "The invitation level changed. Request a new invitation and link again.".to_owned(),
            );
        }
        self.t3
            .link(&other.url, &other.code, host.access.word(), &other.label)
            .await?;
        host.environment = other.environment;
        Ok(())
    }
}

pub(crate) fn check_published(url: &str) -> Result<(), String> {
    if !url.contains(char::is_whitespace)
        && reqwest::Url::parse(url).is_ok_and(|parsed| {
            parsed.scheme() == "https"
                && parsed.domain().is_some_and(|name| {
                    name.trim_end_matches('.').rsplit('.').next() != Some("localhost")
                })
        })
    {
        return Ok(());
    }
    Err(
        "Other computers cannot reach T3 on the inviting host. On Linux, grant the service user \
         permission with sudo tailscale set --operator=$USER. Check whether another app uses \
         Tailscale Serve port 443 and whether T3CODE_TAILSCALE_SERVE disables publishing. \
         Free the port or remove that override, then restart Meta-Harness."
            .into(),
    )
}

fn check_link(address: &str, url: &str) -> Result<(), String> {
    if address
        .strip_prefix("ws://")
        .and_then(|host| host.parse::<std::net::SocketAddr>().ok())
        .is_some_and(|peer| peer.ip().to_canonical().is_loopback())
    {
        return Ok(());
    }
    check_published(url)
}

#[cfg(test)]
impl Links {
    pub(crate) fn disconnected(t3: t3::Verified) -> Self {
        Self {
            name: String::new(),
            t3: t3::Cli::new(t3, PathBuf::new()),
            serial: Default::default(),
            pairing: tokio::sync::Semaphore::new(0),
        }
    }
}

#[test]
fn only_an_explicit_loopback_host_can_link_a_local_t3() {
    let remote = "ws://100.64.0.1:3774";
    let local = "http://127.0.0.1:3773";
    for url in [
        local,
        "https://127.0.0.2",
        "https://[::1]",
        "https://localhost.",
    ] {
        assert!(check_link(remote, url).is_err());
    }
    assert!(check_link("ws://127.0.0.1:3774", local).is_ok());
    assert!(check_link(remote, "https://desk.tail.ts.net").is_ok());
}
