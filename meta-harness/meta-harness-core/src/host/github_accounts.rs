use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Host, each, text};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccountRuleKind {
    Owner,
    Repository,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AccountOverride {
    pub kind: AccountRuleKind,
    pub name: String,
    pub account: String,
    pub signed_in: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AccountCandidate {
    pub kind: AccountRuleKind,
    pub name: String,
    pub account: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AccountProject {
    pub root: String,
    pub repository: String,
    pub inherited: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BrokenAccount {
    pub account: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GitHubAccountHost {
    pub host: String,
    pub active: Option<String>,
    pub default_account: Option<String>,
    pub logins: Vec<String>,
    pub broken: Vec<BrokenAccount>,
    pub environment_variable: Option<String>,
    pub overrides: Vec<AccountOverride>,
    pub candidates: Vec<AccountCandidate>,
    #[serde(default)]
    pub projects: Vec<AccountProject>,
    #[serde(default)]
    pub off: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AccountRule {
    pub host: String,
    #[serde(default)]
    pub scope: Option<(AccountRuleKind, String)>,
    pub account: Option<String>,
}

impl Host {
    pub async fn github_accounts(&self) -> Result<Vec<GitHubAccountHost>, String> {
        let discovery = self
            .client
            .call("server.discoverSourceControl", json!({}))
            .await?;
        let snapshot = super::shell_snapshot(&self.client).await?;
        Ok(account_hosts(
            &discovery,
            &saved_hosts(&self.config().await?),
            &snapshot["snapshot"]["projects"],
        ))
    }

    pub async fn set_github_account(&self, rule: &AccountRule) -> Result<(), String> {
        self.edit_account_hosts(|saved| with_rule(saved, rule))
            .await
    }

    pub async fn set_github_host(&self, host: &str, on: bool) -> Result<(), String> {
        self.edit_account_hosts(|saved| with_host(saved, host, on))
            .await
    }

    async fn edit_account_hosts(
        &self,
        edit: impl FnOnce(Value) -> Result<Value, String>,
    ) -> Result<(), String> {
        let _edit = self.settings_edits.lock().await;
        let hosts = edit(saved_hosts(&self.config().await?))?;
        self.update_settings(json!({"sourceControlHosts": {"github": {"hosts": hosts}}}))
            .await
    }
}

fn saved_hosts(config: &Value) -> Value {
    config["settings"]["sourceControlHosts"]["github"]["hosts"].clone()
}

struct Logins {
    active: Option<String>,
    selectable: Vec<String>,
}

fn rules_of(choice: &Value, key: &str) -> BTreeMap<String, String> {
    choice[key]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, account)| (name.clone(), text(account)))
        .collect()
}

pub(crate) fn account_hosts(
    discovery: &Value,
    saved: &Value,
    projects: &Value,
) -> Vec<GitHubAccountHost> {
    let accounts: Vec<&Value> = each(&discovery["sourceControlProviders"])
        .filter(|provider| provider["kind"] == "github")
        .flat_map(|provider| each(&provider["auth"]["accounts"]))
        .collect();
    let mut hosts: Vec<String> = Vec::new();
    for account in &accounts {
        let host = text(&account["host"]);
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    for (host, choice) in saved.as_object().into_iter().flatten() {
        let saved = choice["account"].is_string()
            || ["owners", "repositories"]
                .iter()
                .any(|key| !rules_of(choice, key).is_empty());
        if saved && !hosts.contains(host) {
            hosts.push(host.clone());
        }
    }
    hosts
        .into_iter()
        .map(|host| {
            let entries = accounts
                .iter()
                .filter(|account| account["host"] == host.as_str());
            account_host(&host, entries.copied().collect(), &saved[&host], projects)
        })
        .collect()
}

fn account_host(
    host: &str,
    entries: Vec<&Value>,
    choice: &Value,
    projects: &Value,
) -> GitHubAccountHost {
    let stored = || {
        entries
            .iter()
            .filter(|entry| entry["environmentVariable"].is_null())
    };
    let signed_in = || stored().filter(|entry| entry["authenticated"] == true);
    let logins = Logins {
        active: signed_in()
            .find(|entry| entry["active"] == true)
            .or_else(|| signed_in().next())
            .map(|entry| text(&entry["account"])),
        selectable: signed_in().map(|entry| text(&entry["account"])).collect(),
    };
    let overrides = [
        (AccountRuleKind::Owner, "owners"),
        (AccountRuleKind::Repository, "repositories"),
    ]
    .into_iter()
    .flat_map(|(kind, key)| {
        rules_of(choice, key)
            .into_iter()
            .map(move |(name, account)| (kind, name, account))
    })
    .map(|(kind, name, account)| AccountOverride {
        signed_in: logins.selectable.contains(&account),
        kind,
        name,
        account,
    })
    .collect();
    GitHubAccountHost {
        host: host.to_owned(),
        default_account: choice["account"].as_str().map(str::to_owned),
        broken: stored()
            .filter(|entry| entry["authenticated"] != true)
            .map(|entry| BrokenAccount {
                account: text(&entry["account"]),
                error: entry["error"].as_str().map(str::to_owned),
            })
            .collect(),
        environment_variable: entries
            .iter()
            .find_map(|entry| entry["environmentVariable"].as_str().map(str::to_owned)),
        overrides,
        candidates: candidates(host, choice, &logins, projects),
        projects: each(projects)
            .filter_map(|project| {
                let (owner, name) = repository_on(host, project)?;
                Some(AccountProject {
                    root: text(&project["workspaceRoot"]),
                    repository: format!("{owner}/{name}"),
                    inherited: effective_account(choice, &logins, &owner),
                })
            })
            .collect(),
        active: logins.active,
        logins: logins.selectable,
        off: choice["enabled"] == false,
    }
}

fn repository_on(host: &str, project: &Value) -> Option<(String, String)> {
    let identity = &project["repositoryIdentity"];
    let part = |key: &str| {
        identity[key]
            .as_str()
            .map(|part| part.trim().to_lowercase())
            .filter(|part| !part.is_empty())
    };
    let on = part("canonicalKey")?.split('/').next()?.trim().to_owned();
    (identity["provider"] == "github" && project["deletedAt"].is_null() && on == host)
        .then_some(())?;
    Some((part("owner")?, part("name")?))
}

fn candidates(
    host: &str,
    choice: &Value,
    logins: &Logins,
    projects: &Value,
) -> Vec<AccountCandidate> {
    let mut owners = BTreeSet::new();
    let mut repositories = BTreeSet::new();
    for (owner, name) in each(projects).filter_map(|project| repository_on(host, project)) {
        repositories.insert(format!("{owner}/{name}"));
        owners.insert(owner);
    }
    let start = |repository: &str| {
        let current = effective_account(choice, logins, repository);
        let other = logins
            .selectable
            .iter()
            .find(|login| Some(*login) != current.as_ref());
        other.or(logins.selectable.first()).cloned()
    };
    let unruled = |key: &str, name: &String| choice[key].get(name).is_none();
    let owners = owners
        .into_iter()
        .filter(|name| unruled("owners", name))
        .map(|name| AccountCandidate {
            kind: AccountRuleKind::Owner,
            account: start(""),
            name,
        });
    let repositories = repositories
        .into_iter()
        .filter(|name| unruled("repositories", name))
        .map(|name| AccountCandidate {
            kind: AccountRuleKind::Repository,
            account: start(&name),
            name,
        });
    owners.chain(repositories).collect()
}

fn effective_account(choice: &Value, logins: &Logins, repository: &str) -> Option<String> {
    let owner = repository.split('/').next().unwrap_or_default();
    [
        &choice["repositories"][repository],
        &choice["owners"][owner],
        &choice["account"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .find(|account| logins.selectable.iter().any(|login| login == account))
    .map(str::to_owned)
    .or_else(|| logins.active.clone())
}

fn named(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn edited(
    saved: Value,
    host: &str,
    edit: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let host = named(host)
        .ok_or("An account choice needs a GitHub host.")?
        .to_lowercase();
    let mut hosts = saved.as_object().cloned().unwrap_or_default();
    let mut choice = hosts
        .get(&host)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    edit(&mut choice)?;
    let ruled = ["account", "owners", "repositories"]
        .iter()
        .any(|key| choice.contains_key(*key));
    let kept = ruled || choice.get("enabled") == Some(&Value::Bool(false));
    put(&mut hosts, &host, kept.then_some(Value::Object(choice)));
    Ok(Value::Object(hosts))
}

pub(crate) fn with_host(saved: Value, host: &str, on: bool) -> Result<Value, String> {
    edited(saved, host, |choice| {
        choice.insert("enabled".to_owned(), Value::Bool(on));
        Ok(())
    })
}

pub(crate) fn with_rule(saved: Value, rule: &AccountRule) -> Result<Value, String> {
    let account = match &rule.account {
        Some(account) => Some(named(account).ok_or("An account choice needs a login.")?),
        None => None,
    };
    edited(saved, &rule.host, |choice| {
        let Some((kind, name)) = &rule.scope else {
            put(choice, "account", account.map(Value::String));
            return Ok(());
        };
        let name = named(name)
            .ok_or("An override needs an owner or a repository.")?
            .to_lowercase();
        let key = match kind {
            AccountRuleKind::Owner => "owners",
            AccountRuleKind::Repository => "repositories",
        };
        let mut rules = choice
            .get(key)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        put(&mut rules, &name, account.map(Value::String));
        let rules = (!rules.is_empty()).then_some(Value::Object(rules));
        put(choice, key, rules);
        Ok(())
    })
}

fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(value) => map.insert(key.to_owned(), value),
        None => map.remove(key),
    };
}
