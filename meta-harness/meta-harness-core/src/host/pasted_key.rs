use serde_json::json;

use super::Host;
use crate::Secret;
use crate::t3::Client;
use crate::util::without_echo;

impl Host {
    pub async fn store_pasted_key(
        &self,
        thread: &str,
        value: &Secret,
    ) -> Result<Option<String>, String> {
        store_pasted_key(&self.client, thread, value).await
    }
}

pub(crate) async fn store_pasted_key(
    client: &Client,
    thread: &str,
    value: &Secret,
) -> Result<Option<String>, String> {
    let config = client.call("server.getConfig", json!({})).await?;
    if config["pastedSecretFiles"] != true {
        return Ok(None);
    }
    let value = value.trim();
    let stored = client
        .call(
            "secrets.storePasted",
            json!({"threadId": thread, "value": value}),
        )
        .await
        .map_err(|error| without_echo(error, &[value], "T3 refused the key."))?;
    match stored["file"].as_str() {
        Some(file) if !file.is_empty() => Ok(Some(file.to_owned())),
        _ => Err("T3 did not say where it keeps the key.".to_owned()),
    }
}
