use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{
    Access, ClientInfo, fitted, held_t3_labels, own_session_labels, paired, pin_t3_label,
    printable, random, revoke,
};
use crate::api::T3Pairing;
use crate::store::{Store, failed};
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

type LinkedHostRow = (String, String, String, String, String, String);

const LINKED_HOST_COLUMNS: &str = "name, address, token, access, environment, client";

fn linked_host_from(row: LinkedHostRow) -> Result<LinkedHost, String> {
    let (name, address, token, access, environment, client) = row;
    Ok(LinkedHost {
        name,
        address,
        token,
        access: Access::parse(&access)
            .ok_or("The Meta-Harness store holds an unknown access level.")?,
        environment,
        client,
    })
}

fn linked_host_row(row: &rusqlite::Row) -> rusqlite::Result<LinkedHostRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

fn linked(db: &Connection) -> Result<Vec<LinkedHost>, String> {
    let mut statement = db
        .prepare(&format!(
            "SELECT {LINKED_HOST_COLUMNS} FROM host_link ORDER BY name"
        ))
        .map_err(failed)?;
    let rows = statement.query_map([], linked_host_row).map_err(failed)?;
    rows.map(|row| linked_host_from(row.map_err(failed)?))
        .collect()
}

fn linked_by(db: &Connection, column: &str, value: &str) -> Result<Option<LinkedHost>, String> {
    db.query_row(
        &format!("SELECT {LINKED_HOST_COLUMNS} FROM host_link WHERE {column} = ?1"),
        [value],
        linked_host_row,
    )
    .optional()
    .map_err(failed)?
    .map(linked_host_from)
    .transpose()
}

pub(crate) fn linked_environment(
    db: &Connection,
    environment: &str,
) -> Result<Option<LinkedHost>, String> {
    linked_by(db, "environment", environment)
}

fn insert_linked_host(db: &Connection, host: &LinkedHost) -> Result<(), String> {
    db.execute(
        &format!("INSERT INTO host_link ({LINKED_HOST_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"),
        params![
            host.name,
            host.address,
            host.token,
            host.access.as_str(),
            host.environment,
            host.client
        ],
    )
    .map(|_| ())
    .map_err(failed)
}

fn pairing_name(host: &str) -> String {
    format!("{}-{}", fitted(host, 59, 95), hex(&random::<2>()))
}

pub(crate) struct Links {
    name: String,
    t3: PathBuf,
    t3_home: PathBuf,
    serial: tokio::sync::Mutex<()>,
    pairing: tokio::sync::Semaphore,
}

impl Links {
    pub(crate) fn new(name: String, t3: PathBuf, t3_home: PathBuf) -> Self {
        Self {
            name,
            t3,
            t3_home,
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
                    paired.access.as_str()
                ));
            }
            Some(asked) => asked,
            None => paired.access,
        };
        let mut host = LinkedHost {
            name: name.clone(),
            address: address.to_owned(),
            token: paired.token,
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
        let listed = t3::links(&self.t3, &self.t3_home).await?;
        if listed
            .iter()
            .any(|link| link.environment_id == host.environment)
        {
            t3::unlink(&self.t3, &self.t3_home, &host.environment).await?;
        }
        store
            .db()
            .execute("DELETE FROM host_link WHERE name = ?1", [name])
            .map_err(failed)?;
        Ok(host.client)
    }

    pub(crate) async fn revoke(&self, store: &Store, name: &str) -> Result<bool, String> {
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
        self.end_pairing_codes().await?;
        self.end_unkept_sessions(&kept).await?;
        revoke(&store.db(), name)
    }

    async fn end_pairing_codes(&self) -> Result<(), String> {
        for code in t3::pairing_codes(&self.t3, &self.t3_home).await? {
            if code.label.as_deref() == Some(t3::LINK_PAIRING_LABEL) {
                t3::revoke_pairing_code(&self.t3, &self.t3_home, &code.id).await?;
            }
        }
        Ok(())
    }

    async fn end_unkept_sessions(&self, kept: &[String]) -> Result<(), String> {
        for session in t3::sessions(&self.t3, &self.t3_home).await? {
            let kept_session = session
                .client
                .label
                .as_deref()
                .is_some_and(|label| kept.iter().any(|kept| kept == label));
            if session.subject == "mcp-client" && !kept_session {
                t3::end_session(&self.t3, &self.t3_home, &session.id).await?;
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
        let labels = own_session_labels(&store.db(), client)?;
        if labels.is_empty() {
            return Ok(false);
        }
        Ok(t3::sessions(&self.t3, &self.t3_home)
            .await?
            .iter()
            .any(|listed| {
                listed.id == session
                    && listed.subject == "mcp-client"
                    && listed
                        .client
                        .label
                        .as_ref()
                        .is_some_and(|label| labels.contains(label))
            }))
    }

    pub(crate) async fn list(&self, store: &Store) -> Result<HostList, String> {
        let listed = t3::links(&self.t3, &self.t3_home).await?;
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
        host: Option<&str>,
        label: &str,
        access: Access,
        url: String,
        environment: String,
    ) -> Result<T3Pairing, String> {
        let _slot = self.pairing.try_acquire().map_err(|_| {
            "Another pairing code is still being made; try again in a moment.".to_owned()
        })?;
        let label = match host {
            Some(client) => {
                if !paired(&store.db(), client)? {
                    return Err("This host is no longer paired here.".to_owned());
                }
                pin_t3_label(&store.db(), client, label)?
            }
            None => label.to_owned(),
        };
        Ok(T3Pairing {
            url,
            code: t3::pairing_code(&self.t3, &self.t3_home, access).await?,
            environment,
            label,
        })
    }

    async fn link_t3(&self, host: &mut LinkedHost, environment_label: &str) -> Result<(), String> {
        let other = tokio::time::timeout(TIMEOUT, async {
            let other = remote::Host::connect_to(&host.address, &host.token, &self.name).await?;
            other.t3_pairing(environment_label).await
        })
        .await
        .map_err(|_| format!("{} did not answer in time.", host.name))??;
        t3::link(
            &self.t3,
            &self.t3_home,
            &other.url,
            &other.code,
            host.access.as_str(),
            &other.label,
        )
        .await?;
        host.environment = other.environment;
        Ok(())
    }
}
