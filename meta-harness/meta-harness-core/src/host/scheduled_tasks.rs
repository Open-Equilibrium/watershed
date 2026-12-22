use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TaskEdit {
    pub title: String,
    pub prompt: String,
    pub schedule: Schedule,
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

#[derive(Default)]
pub(crate) struct Changed {
    pub(crate) copy: Option<Value>,
    pub(crate) webhook: Option<String>,
}

pub(crate) async fn change(
    client: &Client,
    task: &Value,
    change: TaskChange,
) -> Result<Changed, String> {
    let id = &task["id"];
    let mut copy = routine_copy(task);
    match change {
        TaskChange::RunNow => {
            client
                .call("scheduledTasks.runNow", json!({"id": id}))
                .await?;
            return Ok(Changed::default());
        }
        TaskChange::Delete => {
            client
                .call("scheduledTasks.delete", json!({"id": id}))
                .await?;
            return Ok(Changed::default());
        }
        TaskChange::Enabled(enabled) => {
            client
                .call(
                    "scheduledTasks.setEnabled",
                    json!({"id": id, "enabled": enabled}),
                )
                .await?;
            copy["enabled"] = json!(enabled);
            return Ok(Changed {
                copy: Some(copy),
                webhook: None,
            });
        }
        TaskChange::Delivery(delivery) => deliver(task, &mut copy, delivery)?,
        TaskChange::Edit(edit) => {
            copy["title"] = json!(edit.title);
            copy["prompt"] = json!(edit.prompt);
            if routine(task).is_none_or(|kept| kept.schedule != edit.schedule) {
                copy["schedule"] = schedule_json(&edit.schedule);
            }
            if let Some(delivery) = edit.delivery {
                deliver(task, &mut copy, delivery)?;
            }
        }
    }
    for key in ["threadId", "threadMode"] {
        if let Some(value) = task.get(key) {
            copy[key] = value.clone();
        }
    }
    copy["requireExisting"] = json!(true);
    let saved = client.call("scheduledTasks.upsert", copy).await?;
    let saved = &saved["task"];
    let opened = task["schedule"]["type"] != "webhook";
    Ok(Changed {
        copy: Some(routine_copy(saved)),
        webhook: webhook(saved).filter(|_| opened),
    })
}

fn deliver(task: &Value, copy: &mut Value, delivery: Delivery) -> Result<(), String> {
    if routine(task).is_none_or(|task| task.delivery.is_none()) {
        return Err("Each run of this task starts anew, so it has no delivery.".to_owned());
    }
    copy["sendMode"] = json!(delivery.mode());
    Ok(())
}
