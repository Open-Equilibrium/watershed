use serde_json::{Value, json};

use crate::host::github_accounts::{
    AccountRule, AccountRuleKind::*, account_hosts, with_host, with_rule,
};

fn discovery(accounts: Value) -> Value {
    json!({"sourceControlProviders": [
        {"kind": "gitlab", "auth": {"accounts": [{"host": "gitlab.com", "account": "other",
            "active": true, "authenticated": true}]}},
        {"kind": "github", "auth": {"status": "authenticated", "accounts": accounts}},
    ]})
}

fn login(account: &str, active: bool, authenticated: bool) -> Value {
    json!({"host": "github.com", "account": account, "active": active,
        "authenticated": authenticated})
}

fn project(owner: &str, name: &str) -> Value {
    json!({"workspaceRoot": format!("/work/{name}"), "repositoryIdentity": {"canonicalKey": format!("github.com/{owner}/{name}"),
        "provider": "github", "owner": owner, "name": name}})
}

#[test]
fn a_github_host_lists_its_logins_its_overrides_and_what_can_still_be_overridden() {
    let saved = json!({"github.com": {"account": "home", "owners": {"acme": "work"},
        "repositories": {"acme/site": "left"}}, "ghe.example": {"owners": {"team": "gone"}}});
    let mut broken = login("stale", false, false);
    broken["error"] = json!("The token expired.");
    let hosts = account_hosts(
        &discovery(json!([
            login("home", true, true),
            login("work", false, true),
            broken
        ])),
        &saved,
        &json!([
            project("Acme", "Site"),
            project("Acme", "App"),
            project("me", "notes")
        ]),
    );
    assert_eq!(hosts.len(), 2);
    let github = &hosts[0];
    assert_eq!(github.host, "github.com");
    assert_eq!(github.active.as_deref(), Some("home"));
    assert_eq!(github.default_account.as_deref(), Some("home"));
    assert_eq!(github.logins, ["home", "work"]);
    assert_eq!(github.broken[0].account, "stale");
    assert_eq!(
        github.broken[0].error.as_deref(),
        Some("The token expired.")
    );
    let overrides: Vec<_> = github
        .overrides
        .iter()
        .map(|rule| (rule.kind, &*rule.name, &*rule.account, rule.signed_in))
        .collect();
    assert_eq!(
        overrides,
        [
            (Owner, "acme", "work", true),
            (Repository, "acme/site", "left", false)
        ]
    );
    let candidates: Vec<_> = github
        .candidates
        .iter()
        .map(|found| (found.kind, &*found.name, found.account.as_deref()))
        .collect();
    assert_eq!(
        candidates,
        [
            (Owner, "me", Some("work")),
            (Repository, "acme/app", Some("home")),
            (Repository, "me/notes", Some("work")),
        ],
        "an override starts on the first login that changes something"
    );
    let projects: Vec<_> = github
        .projects
        .iter()
        .map(|found| (&*found.root, &*found.repository, found.inherited.as_deref()))
        .collect();
    assert_eq!(
        projects,
        [
            ("/work/Site", "acme/site", Some("work")),
            ("/work/App", "acme/app", Some("work")),
            ("/work/notes", "me/notes", Some("home")),
        ],
        "a project without its own rule follows its owner"
    );
    assert_eq!(hosts[1].host, "ghe.example");
    assert!(hosts[1].logins.is_empty() && !hosts[1].overrides[0].signed_in);
}

#[test]
fn a_saved_default_account_stays_listed_once_its_host_has_no_login() {
    let saved = json!({"github.com": {"account": "home"}, "ghe.example": {"enabled": false}});
    let hosts = account_hosts(&discovery(json!([])), &saved, &json!([]));
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].host, "github.com");
    assert_eq!(hosts[0].default_account.as_deref(), Some("home"));
}

#[test]
fn a_token_variable_is_named_and_is_no_login_to_choose() {
    let mut entry = login("ci", true, true);
    entry["environmentVariable"] = json!("GH_TOKEN");
    let hosts = account_hosts(&discovery(json!([entry])), &Value::Null, &json!([]));
    assert_eq!(hosts[0].environment_variable.as_deref(), Some("GH_TOKEN"));
    assert!(hosts[0].logins.is_empty() && hosts[0].active.is_none());
}

#[test]
fn a_rule_changes_only_its_own_entry_and_an_empty_host_leaves_the_settings() {
    let rule = |scope: Option<(_, &str)>, account: Option<&str>| AccountRule {
        host: "GitHub.com".into(),
        scope: scope.map(|(kind, name)| (kind, name.to_owned())),
        account: account.map(str::to_owned),
    };
    let saved = json!({"ghe.example": {"account": "team"}});
    let owner = with_rule(saved, &rule(Some((Owner, " Acme ")), Some("work"))).unwrap();
    let kept = json!({"account": "team"});
    assert_eq!(
        owner,
        json!({"ghe.example": kept, "github.com": {"owners": {"acme": "work"}}})
    );
    let both = with_rule(owner, &rule(None, Some("home"))).unwrap();
    assert_eq!(
        both["github.com"],
        json!({"account": "home", "owners": {"acme": "work"}})
    );
    let default = with_rule(both, &rule(Some((Owner, "acme")), None)).unwrap();
    assert_eq!(default["github.com"], json!({"account": "home"}));
    let none = with_rule(default, &rule(None, None)).unwrap();
    assert_eq!(none, json!({"ghe.example": kept}));

    let off = json!({"github.com": {"enabled": false, "account": "home"}});
    let still_off = with_rule(off, &rule(None, None)).unwrap();
    assert_eq!(still_off, json!({"github.com": {"enabled": false}}));
    assert!(with_rule(json!({}), &rule(Some((Repository, " ")), None)).is_err());
    assert!(with_rule(json!({}), &rule(None, Some(" "))).is_err());
}

#[test]
fn a_host_turned_off_keeps_its_rules_and_leaves_the_settings_once_on_without_any() {
    let ruled = json!({"github.com": {"account": "home"}});
    let off = with_host(ruled, " GitHub.com ", false).unwrap();
    assert_eq!(
        off,
        json!({"github.com": {"enabled": false, "account": "home"}})
    );
    let found = discovery(json!([login("home", true, true)]));
    assert!(account_hosts(&found, &off, &json!([]))[0].off);
    let on = with_host(off, "github.com", true).unwrap();
    assert!(!account_hosts(&found, &on, &json!([]))[0].off);
    assert_eq!(on["github.com"]["account"], "home");

    let bare = with_host(json!({}), "github.com", false).unwrap();
    assert_eq!(bare, json!({"github.com": {"enabled": false}}));
    assert_eq!(
        with_host(bare, "github.com", true).unwrap(),
        json!({}),
        "a host with nothing chosen is on without an entry"
    );
    assert!(with_host(json!({}), " ", false).is_err());
}
