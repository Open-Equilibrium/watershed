use serde_json::{Value, json};

use super::Client;
use super::answer::each;

pub(crate) const WRITE_DENIED: &str =
    "T3 cannot write settings (EACCES). Check file and folder permissions.";

impl Client {
    pub(crate) async fn config(&self) -> Result<Value, String> {
        self.call("server.getConfig", json!({})).await
    }

    pub(crate) async fn change_settings(&self, patch: Value) -> Result<(), String> {
        let payload = json!({"patch": patch});
        self.call("server.updateSettings", payload).await.map(drop)
    }

    pub(crate) async fn change_instance(
        &self,
        patch: Value,
        operation: &str,
        instance: &str,
        entry: Option<Value>,
    ) -> Result<(), String> {
        let mut mutation = json!({"operation": operation, "instanceId": instance});
        if let Some(entry) = entry {
            mutation["instance"] = entry;
        }
        let payload = json!({"patch": patch, "providerInstanceMutation": mutation});
        self.call("server.updateSettings", payload).await.map(drop)
    }
}

pub(crate) fn provider_of<'a, T: ?Sized>(config: &'a Value, instance: &T) -> Option<&'a Value>
where
    Value: PartialEq<T>,
{
    each(&config["providers"]).find(|provider| &provider["instanceId"] == instance)
}
