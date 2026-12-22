use serde_json::{Value, json};

use super::fake_t3::{Fake, ok};
use crate::host::provider_instances::{InstanceChange, NewInstance, change};

fn config() -> Value {
    json!({
        "settings": {
            "textGenerationModelSelection": {"instanceId": "claude_work", "model": "haiku"},
            "providerInstances": {
                "claudeAgent": {"driver": "claudeAgent", "config": {"homePath": "/m/claude"}},
                "claude_work": {"driver": "claudeAgent", "displayName": "Work",
                    "environment": [{"name": "KEY", "value": "", "sensitive": true,
                        "valueRedacted": true}],
                    "config": {"homePath": "/w", "enabled": false, "customModels": [
                        "one", {"slug": "two", "name": "Two"}]}},
                "agent": {"driver": "acpRegistry", "config": {"source": "local"}},
            },
        },
        "providers": [
            {"instanceId": "codex", "driver": "codex", "models": [
                {"slug": "gpt-6", "name": "GPT", "isCustom": false}]},
            {"instanceId": "claudeAgent", "driver": "claudeAgent"},
            {"instanceId": "claude_work", "driver": "claudeAgent", "models": [
                {"slug": "haiku", "name": "Haiku", "isCustom": false},
                {"slug": "one", "name": "one", "isCustom": true}]},
            {"instanceId": "agent", "driver": "acpRegistry"},
            {"instanceId": "antigravity", "driver": "antigravity"},
        ],
    })
}

async fn written(instance: &str, wanted: InstanceChange) -> Result<Value, String> {
    let fake = Fake::start(|tag, _, id| {
        vec![ok(
            id,
            if tag == "server.getConfig" {
                config()
            } else {
                json!({})
            },
        )]
    })
    .await;
    change(&fake.client().await, instance, &wanted).await?;
    let mut sent = fake.payloads("server.updateSettings");
    assert_eq!(sent.len(), 1);
    Ok(sent.remove(0))
}

fn new(driver: &str) -> NewInstance {
    NewInstance {
        driver: driver.to_owned(),
        name: Some(" Work ".to_owned()),
        home: Some("~/.work".to_owned()),
        shadow_home: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_added_instance_is_stored_as_t3_stores_it_and_never_replaces_one() {
    let sent = written("codex_work", InstanceChange::Add(new("codex")))
        .await
        .unwrap();
    assert_eq!(
        sent,
        json!({"patch": {}, "providerInstanceMutation": {
            "operation": "create", "instanceId": "codex_work", "instance": {
                "driver": "codex", "enabled": true, "displayName": "Work",
                "config": {"setupMode": "existing", "homePath": "~/.work"}}}})
    );
    for (instance, driver, why) in [
        ("claude_work", "claudeAgent", "already exists"),
        ("antigravity", "antigravity", "already exists"),
        ("2nd", "codex", "start with a letter"),
        ("a b", "codex", "start with a letter"),
        ("", "codex", "required"),
        ("other", "acpRegistry", "cannot be added"),
        ("other", "nothing", "cannot be added"),
    ] {
        let refused = written(instance, InstanceChange::Add(new(driver))).await;
        assert!(refused.clone().unwrap_err().contains(why), "{refused:?}");
    }
    let long = "a".repeat(65);
    let refused = written(&long, InstanceChange::Add(new("codex"))).await;
    assert!(refused.unwrap_err().contains("64 characters"));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_added_instance_can_be_removed() {
    assert_eq!(
        written("claude_work", InstanceChange::Remove)
            .await
            .unwrap(),
        json!({"patch": {}, "providerInstanceMutation": {
            "operation": "remove", "instanceId": "claude_work"}})
    );
    for kept in ["claudeAgent", "codex", "agent", "gone"] {
        assert!(
            written(kept, InstanceChange::Remove).await.is_err(),
            "{kept}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switch_keeps_the_instance_and_frees_the_text_generation_model() {
    let on = written("claude_work", InstanceChange::Enable(true))
        .await
        .unwrap();
    let instance = &on["providerInstanceMutation"]["instance"];
    assert_eq!(on["patch"], json!({}));
    assert_eq!(instance["enabled"], json!(true));
    assert_eq!(instance["config"].get("enabled"), None);
    assert_eq!(instance["config"]["homePath"], "/w");
    assert_eq!(instance["environment"][0]["valueRedacted"], true);
    let off = written("claude_work", InstanceChange::Enable(false))
        .await
        .unwrap();
    assert_eq!(
        off["patch"]["textGenerationModelSelection"]["instanceId"],
        "codex"
    );
    let other = written("codex", InstanceChange::Enable(false))
        .await
        .unwrap();
    assert_eq!(other["patch"], json!({}));
    assert_eq!(
        other["providerInstanceMutation"]["instance"],
        json!({"driver": "codex", "enabled": false})
    );
    assert!(
        written("gone", InstanceChange::Enable(true))
            .await
            .unwrap_err()
            .contains("gone")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_model_is_added_and_removed_beside_the_others() {
    let models = |sent: Value| {
        sent["providerInstanceMutation"]["instance"]["config"]["customModels"].clone()
    };
    let two = json!({"slug": "two", "name": "Two"});
    let add = |model: &str| written("claude_work", InstanceChange::AddModel(model.to_owned()));
    assert_eq!(
        models(add(" three ").await.unwrap()),
        json!(["one", two, "three"])
    );
    let remove = InstanceChange::RemoveModel("one".to_owned());
    assert_eq!(
        models(written("claude_work", remove).await.unwrap()),
        json!([two])
    );
    let long = "m".repeat(257);
    for (model, why) in [
        (" ", "Enter a model slug."),
        ("haiku", "That model is already built in."),
        ("two", "That custom model is already saved."),
        (&*long, "256 characters or less"),
    ] {
        assert!(add(model).await.unwrap_err().contains(why), "{model}");
    }
    let fixed = InstanceChange::AddModel("new".to_owned());
    assert!(written("antigravity", fixed).await.is_err());
}
