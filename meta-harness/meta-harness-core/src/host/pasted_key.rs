use serde_json::json;

use super::Host;
use crate::Secret;
use crate::t3::answer::filled;
use crate::util::without_echo;

impl Host {
    pub async fn store_pasted_key(
        &self,
        thread: &str,
        value: &Secret,
    ) -> Result<Option<String>, String> {
        if self.config().await?["pastedSecretFiles"] != true {
            return Ok(None);
        }
        let value = value.trim();
        let key = json!({"threadId": thread, "value": value});
        let stored = self
            .ask("secrets.storePasted", key)
            .await
            .map_err(|error| without_echo(error, &[value], "T3 refused the key."))?;
        let file = filled(&stored["file"]);
        file.map(Some)
            .ok_or_else(|| "T3 did not say where it keeps the key.".to_owned())
    }
}
