use super::{Thread, record::turn_of};
use crate::event::{
    ApprovalOption, PendingRequest, Question, Request, RequestId, SecretField, SecretRequest,
};
use crate::t3::Projection;
use serde_json::{Value, json};
use std::collections::HashMap;

pub(super) fn pending(projection: &Projection, item: &Value) -> Option<PendingRequest> {
    if item["type"] == "secret_request" {
        return (item["secretStatus"] == "pending").then(|| PendingRequest {
            id: RequestId(item["id"].as_str().unwrap_or_default().to_owned()),
            turn: turn_of(projection, item),
            request: Request::Secret(secret(item)),
        });
    }
    let kind = item["type"].as_str()?;
    if !matches!(kind, "approval_request" | "user_input_request") {
        return None;
    }
    let id = &item["requestId"];
    let waiting = projection
        .runtime_requests
        .iter()
        .any(|r| &r["id"] == id && r["status"] == "pending");
    if !waiting {
        return None;
    }
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let request = if kind == "approval_request" {
        let options = if item["options"].as_array().is_none_or(Vec::is_empty) {
            [
                ("cancel", "Cancel"),
                ("decline", "Decline"),
                ("acceptForSession", "Always allow this session"),
                ("accept", "Approve"),
            ]
            .into_iter()
            .map(|(decision, label)| ApprovalOption {
                decision: decision.to_owned(),
                label: label.to_owned(),
                warning: None,
                scope: None,
            })
            .collect()
        } else {
            serde_json::from_value(item["options"].clone()).unwrap_or_default()
        };
        Request::Approval {
            kind: text(&item["requestKind"]),
            prompt: text(&item["prompt"]),
            reason: item["reason"].as_str().map(str::to_owned),
            options,
        }
    } else {
        Request::Questions(
            item["questions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|q| Question {
                    id: text(&q["id"]),
                    header: text(&q["header"]),
                    question: text(&q["question"]),
                    options: q["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|o| (text(&o["label"]), text(&o["description"])))
                        .collect(),
                    multi_select: q["multiSelect"].as_bool().unwrap_or_default(),
                    custom: q["allowCustomAnswer"].as_bool().unwrap_or_default(),
                })
                .collect(),
        )
    };
    Some(PendingRequest {
        id: RequestId(text(id)),
        turn: turn_of(projection, item),
        request,
    })
}

fn secret(item: &Value) -> SecretRequest {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let optional = |value: &Value| value.as_str().map(str::to_owned);
    let fields = match item["fields"].as_array() {
        Some(fields) => fields
            .iter()
            .map(|f| SecretField {
                name: text(&f["name"]),
                label: text(&f["label"]),
                placeholder: optional(&f["placeholder"]),
                secret: f["secret"] != false,
                optional: f["optional"] == true,
            })
            .collect(),
        None => vec![SecretField {
            name: String::new(),
            label: text(&item["label"]),
            placeholder: optional(&item["placeholder"]),
            secret: true,
            optional: false,
        }],
    };
    SecretRequest {
        label: text(&item["label"]),
        reason: text(&item["reason"]),
        url: optional(&item["url"]),
        file: item["delivery"] == "file",
        fields,
    }
}

impl Thread {
    pub(crate) fn answers_live(&self, request: &str) -> bool {
        let state = self.state();
        let mut requests = state.projection.runtime_requests.iter();
        requests
            .any(|asked| asked["id"] == request && asked["responseCapability"]["type"] == "live")
    }

    pub async fn answer(
        &self,
        request: &RequestId,
        answers: &[(String, Vec<String>)],
    ) -> Result<(), String> {
        let multiple = {
            let state = self.state();
            let projection = &state.projection;
            projection
                .turn_items
                .iter()
                .filter(|item| {
                    item["requestId"] == request.0 && item["type"] == "user_input_request"
                })
                .filter_map(|item| pending(projection, item))
                .flat_map(|r| match r.request {
                    Request::Questions(qs) => qs,
                    _ => Vec::new(),
                })
                .filter(|q| q.multi_select)
                .map(|q| q.id)
                .collect::<std::collections::HashSet<_>>()
        };
        let answers: serde_json::Map<String, Value> = answers
            .iter()
            .map(|(id, values)| {
                let value = match values.as_slice() {
                    [one] if !multiple.contains(id) => json!(one),
                    _ => json!(values),
                };
                (id.clone(), value)
            })
            .collect();
        self.dispatch(json!({
            "type": "runtime-request.respond",
            "requestId": request.0,
            "answers": answers,
        }))
        .await
    }

    pub async fn answer_secret(
        &self,
        request: &RequestId,
        values: Vec<(String, crate::Secret)>,
    ) -> Result<(), String> {
        let fields = self
            .state()
            .projection
            .turn_items
            .iter()
            .find(|item| item["id"] == request.0 && item["type"] == "secret_request")
            .map(|item| item["fields"].as_array().cloned())
            .ok_or("This secret request no longer exists.")?;
        let values: Vec<(&str, &str)> = values
            .iter()
            .map(|(name, value)| (name.as_str(), value.trim()))
            .filter(|(_, value)| !value.is_empty())
            .collect();
        let missing = fields
            .iter()
            .flatten()
            .any(|f| f["optional"] != true && values.iter().all(|(name, _)| f["name"] != *name));
        if missing {
            return Err("Enter every value.".to_owned());
        }
        if values.is_empty() {
            return Err("Enter at least one value.".to_owned());
        }
        let answer = match values.as_slice() {
            _ if fields.is_some() => {
                json!({"type": "save", "values": values.iter().copied().collect::<HashMap<_, _>>()})
            }
            [(_, secret)] => json!({"type": "save", "secret": secret}),
            _ => return Err("This request asks for different values.".to_owned()),
        };
        self.answer_request(request, answer).await.map_err(|error| {
            let secrets: Vec<&str> = values.iter().map(|(_, value)| *value).collect();
            crate::util::without_echo(error, &secrets, "T3 refused the answer.")
        })
    }

    pub async fn decline_secret(&self, request: &RequestId) -> Result<(), String> {
        self.answer_request(request, json!({"type": "decline"}))
            .await
    }

    async fn answer_request(&self, request: &RequestId, answer: Value) -> Result<(), String> {
        self.client
            .call(
                "secrets.answerRequest",
                json!({"threadId": self.id, "turnItemId": request.0, "answer": answer}),
            )
            .await
            .map(drop)
    }
}
