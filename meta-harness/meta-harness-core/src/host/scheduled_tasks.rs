use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Host;
use crate::agents::routine_copy;
use crate::t3::{Client, Watch};
use crate::thread::details::{routine, schedule_json, webhook};
use crate::{Automation, Delivery, Schedule};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ScheduledTask {
    pub automation: Automation,
    pub prompt: String,
    pub thread: Option<String>,
    pub failure: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct TaskEdit {
    pub title: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<Schedule>,
    pub delivery: Option<Delivery>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskChange {
    Enabled(bool),
    Delivery(Delivery),
    Edit(TaskEdit),
    RunNow,
    Delete,
}

impl Host {
    pub async fn watch_scheduled_tasks(&self) -> Result<Watch<Vec<ScheduledTask>>, String> {
        let stream = self
            .client
            .stream("scheduledTasks.subscribe", json!({}))
            .await?;
        Watch::follow(stream, |list| {
            list["tasks"]
                .as_array()
                .map(|tasks| tasks.iter().filter_map(scheduled_task).collect())
        })
        .await
    }
}

pub(crate) fn scheduled_task(task: &Value) -> Option<ScheduledTask> {
    let text = |key: &str| task[key].as_str().map(str::to_owned);
    Some(ScheduledTask {
        automation: routine(task)?,
        prompt: text("prompt").unwrap_or_default(),
        thread: text("threadId").filter(|_| task["threadMode"] != "new_thread"),
        failure: text("lastRunError"),
    })
}

pub(crate) fn find(list: &Value, id: &str) -> Result<Value, String> {
    list["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|task| task["id"] == id)
        .cloned()
        .ok_or_else(|| "This scheduled task no longer exists.".to_owned())
}

pub(crate) enum Changed {
    Fields(Map<String, Value>),
    Removed,
}

pub(crate) async fn change(
    client: &Client,
    task: &Value,
    change: TaskChange,
) -> Result<(Changed, Option<String>), String> {
    let id = &task["id"];
    let edit = match change {
        TaskChange::RunNow => {
            client
                .call("scheduledTasks.runNow", json!({"id": id}))
                .await?;
            return Ok((Changed::Fields(Map::new()), None));
        }
        TaskChange::Delete => {
            client
                .call("scheduledTasks.delete", json!({"id": id}))
                .await?;
            return Ok((Changed::Removed, None));
        }
        TaskChange::Enabled(enabled) => {
            client
                .call(
                    "scheduledTasks.setEnabled",
                    json!({"id": id, "enabled": enabled}),
                )
                .await?;
            let fields = Map::from_iter([("enabled".to_owned(), json!(enabled))]);
            return Ok((Changed::Fields(fields), None));
        }
        TaskChange::Delivery(delivery) => TaskEdit {
            delivery: Some(delivery),
            ..TaskEdit::default()
        },
        TaskChange::Edit(edit) => edit,
    };
    let kept = routine(task);
    if edit.delivery.is_some() && kept.as_ref().is_none_or(|kept| kept.delivery.is_none()) {
        return Err("Each run of this task starts anew, so it has no delivery.".to_owned());
    }
    let schedule = edit.schedule.map(|schedule| match &kept {
        Some(kept) if kept.schedule == schedule => task["schedule"].clone(),
        _ => schedule_json(&schedule),
    });
    let touched: Vec<_> = [
        ("title", edit.title.map(Value::from)),
        ("prompt", edit.prompt.map(Value::from)),
        ("schedule", schedule),
        ("sendMode", edit.delivery.map(|to| to.mode().into())),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key, value?)))
    .collect();
    if touched.is_empty() {
        return Ok((Changed::Fields(Map::new()), None));
    }
    let mut copy = routine_copy(task);
    for key in ["threadId", "threadMode"] {
        if let Some(value) = task.get(key) {
            copy[key] = value.clone();
        }
    }
    for (key, value) in &touched {
        copy[*key] = value.clone();
    }
    copy["requireExisting"] = json!(true);
    let saved = client.call("scheduledTasks.upsert", copy).await?;
    let saved = &saved["task"];
    let opened = task["schedule"]["type"] != "webhook";
    let fields = touched
        .into_iter()
        .map(|(key, _)| (key.to_owned(), saved[key].clone()))
        .collect();
    Ok((Changed::Fields(fields), webhook(saved).filter(|_| opened)))
}
