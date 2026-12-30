use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::event::Secret;
use crate::git::{optional, shown};
use crate::host::{Host, each, text};
use crate::t3::millis;
use crate::thread::details::schedule_json;
use crate::{Schedule, ScheduleKind, ShownName, ShownText};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FilterTest {
    Equals,
    NotEquals,
    In,
    StartsWith,
    Exists,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WebhookFilter {
    pub path: ShownName,
    pub test: FilterTest,
    pub values: Vec<ShownName>,
}

impl WebhookFilter {
    fn to_t3(&self) -> Value {
        let mut filter = json!({"path": self.path, "op": self.test});
        match self.test {
            FilterTest::Exists => {}
            FilterTest::In => filter["value"] = json!(self.values),
            _ => filter["value"] = json!(self.values.first().map_or("", |value| value)),
        }
        filter
    }

    fn from_t3(filter: &Value) -> Option<Self> {
        Some(Self {
            path: filter["path"].as_str()?.into(),
            test: serde_json::from_value(filter["op"].clone()).ok()?,
            values: match &filter["value"] {
                Value::String(value) => vec![value.clone().into()],
                values => each(values).map(shown).collect(),
            },
        })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WebhookSignature {
    pub header: ShownName,
    pub encoding: String,
    pub prefix: ShownName,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct WebhookSettings {
    pub signature: Option<WebhookSignature>,
    pub filters: Vec<WebhookFilter>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SignatureEdit {
    Remove,
    Check {
        signature: WebhookSignature,
        secret: Option<Secret>,
    },
}

impl SignatureEdit {
    pub(super) fn to_t3(&self) -> Value {
        let Self::Check { signature, secret } = self else {
            return Value::Null;
        };
        let mut sent = json!(signature);
        if let Some(secret) = secret.as_deref().map(str::trim)
            && !secret.is_empty()
        {
            sent["secret"] = json!(secret);
        }
        sent
    }
}

pub(super) fn settings(task: &Value) -> Option<WebhookSettings> {
    let schedule = &task["schedule"];
    if schedule["type"] != "webhook" {
        return None;
    }
    let signature = &schedule["signature"];
    Some(WebhookSettings {
        signature: signature.is_object().then(|| WebhookSignature {
            header: shown(&signature["header"]),
            encoding: text(&signature["encoding"]),
            prefix: shown(&signature["prefix"]),
        }),
        filters: each(&schedule["filters"])
            .map(WebhookFilter::from_t3)
            .collect::<Option<_>>()?,
    })
}

pub(super) fn schedule(schedule: &Schedule, filters: Option<&[WebhookFilter]>) -> Value {
    let mut sent = schedule_json(schedule);
    if schedule.kind == ScheduleKind::Webhook {
        sent["filters"] = self::filters(filters.unwrap_or_default());
    }
    sent
}

pub(super) fn filters(filters: &[WebhookFilter]) -> Value {
    filters.iter().map(WebhookFilter::to_t3).collect()
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WebhookDelivery {
    pub id: String,
    pub received_ms: Option<u64>,
    pub method: ShownName,
    pub outcome: ShownName,
    pub signature_verified: bool,
    pub pending: bool,
    pub missing: Vec<ShownName>,
    pub error: Option<ShownText>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct WebhookRequest {
    pub delivery: WebhookDelivery,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub truncated: bool,
    pub prompt: Option<String>,
}

impl std::fmt::Debug for WebhookRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookRequest")
            .field("delivery", &self.delivery)
            .finish_non_exhaustive()
    }
}

pub(crate) fn delivery(sent: &Value) -> Option<WebhookDelivery> {
    Some(WebhookDelivery {
        id: sent["id"].as_str()?.to_owned(),
        received_ms: millis(&sent["receivedAt"]),
        method: shown(&sent["method"]),
        outcome: shown(&sent["outcome"]),
        signature_verified: sent["signatureVerified"] == true,
        pending: sent["pendingWindow"] == true,
        missing: each(&sent["missingFields"]).map(shown).collect(),
        error: optional(&sent["error"]),
    })
}

pub(crate) fn request(sent: &Value) -> Option<WebhookRequest> {
    Some(WebhookRequest {
        delivery: delivery(sent)?,
        query: text(&sent["query"]),
        headers: sent["headers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.clone(), text(value)))
            .collect(),
        body: text(&sent["body"]),
        truncated: sent["bodyTruncated"] == true,
        prompt: sent["renderedPrompt"].as_str().map(str::to_owned),
    })
}

pub(crate) fn address(task: &Value, host: &str) -> Option<Secret> {
    let endpoint = &task["webhook"];
    let reached = |path| format!("{}{path}", host.trim_end_matches('/'));
    let address = endpoint["url"].as_str().map(str::to_owned);
    address
        .or_else(|| endpoint["path"].as_str().map(reached))
        .map(Secret::from)
}

const NO_ADDRESS: &str = "This task has no webhook address.";

impl Host {
    pub(crate) async fn webhook_address(&self, task: &Value) -> Option<Secret> {
        if task["webhook"].is_null() {
            return None;
        }
        let host = self
            .peer_url()
            .await
            .unwrap_or_else(|_| self.origin.clone());
        address(task, &host)
    }

    pub async fn task_webhook(&self, id: &str) -> Result<Secret, String> {
        let task = super::find(&self.scheduled_tasks().await?, id)?;
        self.webhook_for(&task).await
    }

    pub(crate) async fn webhook_for(&self, task: &Value) -> Result<Secret, String> {
        self.webhook_address(task)
            .await
            .ok_or_else(|| NO_ADDRESS.to_owned())
    }

    pub async fn renew_task_webhook(&self, id: &str) -> Result<Secret, String> {
        let renewed = self
            .client
            .call("scheduledTasks.rotateWebhookToken", json!({"id": id}))
            .await?;
        self.webhook_for(&renewed["task"]).await
    }

    pub async fn task_deliveries(&self, id: &str) -> Result<Vec<WebhookDelivery>, String> {
        let listed = self
            .client
            .call(
                "scheduledTasks.listWebhookDeliveries",
                json!({"id": id, "acceptAnyOutcome": true}),
            )
            .await?;
        Ok(each(&listed["deliveries"]).filter_map(delivery).collect())
    }

    pub async fn task_request(&self, id: &str, delivery: &str) -> Result<WebhookRequest, String> {
        let found = self
            .client
            .call(
                "scheduledTasks.getWebhookDelivery",
                json!({"id": id, "deliveryId": delivery, "acceptAnyOutcome": true}),
            )
            .await?;
        request(&found["delivery"]).ok_or_else(|| "T3 sent no request.".to_owned())
    }
}
