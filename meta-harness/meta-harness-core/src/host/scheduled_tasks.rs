use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

mod setup;
mod webhook;

#[cfg(test)]
pub(crate) use setup::projects;
pub use setup::{NewTask, TaskDestination, TaskProject, TaskSetup, TaskWorkspace};
pub use webhook::{
    FilterTest, SignatureEdit, WebhookDelivery, WebhookFilter, WebhookRequest, WebhookSettings,
    WebhookSignature,
};
#[cfg(test)]
pub(crate) use webhook::{address, request};

use super::Host;
use crate::agents::{AddedRoutine, routine_copy};
use crate::event::Secret;
use crate::t3::{Client, Watch};
use crate::thread::details::routine;
use crate::util::echoes;
use crate::{Automation, Delivery, ModelChoice, Permissions, Schedule};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ScheduledTask {
    pub automation: Automation,
    pub prompt: String,
    pub thread: Option<String>,
    pub failure: Option<String>,
    #[serde(default)]
    pub setup: Option<TaskSetup>,
    #[serde(default)]
    pub webhook: Option<WebhookSettings>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct TaskEdit {
    pub title: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<Schedule>,
    pub delivery: Option<Delivery>,
    pub filters: Option<Vec<WebhookFilter>>,
    pub signature: Option<SignatureEdit>,
    pub project: Option<String>,
    pub destination: Option<TaskDestination>,
    pub workspace: Option<TaskWorkspace>,
    pub model: Option<ModelChoice>,
    pub permissions: Option<Permissions>,
}

impl TaskEdit {
    fn sets_up(&self) -> bool {
        self.project.is_some()
            || self.destination.is_some()
            || self.workspace.is_some()
            || self.model.is_some()
            || self.permissions.is_some()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TaskChange {
    Enabled(bool),
    Delivery(Delivery),
    Edit(Box<TaskEdit>),
    RunNow,
    Delete,
}

impl TaskChange {
    pub(crate) fn sets_up(&self) -> bool {
        matches!(self, Self::Edit(edit) if edit.sets_up())
    }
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

    pub async fn add_task(&self, task: &NewTask) -> Result<AddedRoutine, String> {
        let saved = save(&self.client, task.to_t3()).await?;
        self.added_task(&saved).await
    }

    pub(crate) async fn added_task(&self, task: &Value) -> Result<AddedRoutine, String> {
        Ok(AddedRoutine {
            id: task["id"]
                .as_str()
                .ok_or("T3 saved the scheduled task without an id")?
                .to_owned(),
            webhook: self.webhook_address(task).await,
        })
    }
}

pub(crate) async fn save(client: &Client, task: Value) -> Result<Value, String> {
    let signature = &task["schedule"]["signature"];
    let secret = signature["secret"].as_str().map(str::to_owned);
    match client.call("scheduledTasks.upsert", task).await {
        Ok(mut answer) => Ok(answer["task"].take()),
        Err(error) if secret.is_some_and(|secret| echoes(&error, &secret)) => {
            Err("T3 refused the signing secret.".to_owned())
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn scheduled_task(task: &Value) -> Option<ScheduledTask> {
    let text = |key: &str| task[key].as_str().map(str::to_owned);
    Some(ScheduledTask {
        automation: routine(task)?,
        prompt: text("prompt").unwrap_or_default(),
        thread: text("threadId").filter(|_| task["threadMode"] != "new_thread"),
        failure: text("lastRunError"),
        setup: setup::setup(task),
        webhook: webhook::settings(task),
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

const IN_SCHEDULE: [&str; 2] = ["filters", "signature"];

fn set(task: &mut Value, fields: &Map<String, Value>) {
    let (inner, outer): (Vec<_>, Vec<_>) = fields
        .iter()
        .partition(|(key, _)| IN_SCHEDULE.contains(&key.as_str()));
    for (key, value) in outer {
        task[key] = value.clone();
    }
    if task["schedule"]["type"] != "webhook" {
        return;
    }
    for (key, value) in inner {
        match task["schedule"].as_object_mut() {
            Some(schedule) if key == "filters" && value.is_null() => drop(schedule.remove(key)),
            _ => task["schedule"][key] = value.clone(),
        }
    }
}

pub(crate) enum Changed {
    Fields(Map<String, Value>),
    Removed,
}

impl Changed {
    pub(crate) fn saved(touched: Map<String, Value>, saved: &Value) -> Self {
        Self::Fields(
            touched
                .into_iter()
                .map(|(key, _)| {
                    let value = match IN_SCHEDULE.contains(&key.as_str()) {
                        true => saved["schedule"][&key].clone(),
                        false => saved[&key].clone(),
                    };
                    (key, value)
                })
                .collect(),
        )
    }

    pub(crate) fn absorb(&self, id: &str, routines: &mut Vec<Value>) {
        match self {
            Self::Fields(fields) => {
                for routine in routines.iter_mut().filter(|routine| routine["id"] == id) {
                    set(routine, fields);
                }
            }
            Self::Removed => routines.retain(|routine| routine["id"] != id),
        }
    }
}

pub(crate) async fn run_now(client: &Client, task: &Value) -> Result<(), String> {
    let shell = client.shell().await?;
    let mut threads = super::each(&shell["snapshot"]["threads"]);
    let bound = threads.find(|thread| thread["id"] == task["threadId"]);
    let instance = &bound.unwrap_or(task)["modelSelection"]["instanceId"];
    let using = client.using(instance.as_str().unwrap_or_default()).await?;
    let run = using.call("scheduledTasks.runNow", json!({"id": task["id"]}));
    run.await.map(drop)
}

pub(crate) async fn change(
    host: &Host,
    task: &Value,
    change: TaskChange,
) -> Result<(Changed, Option<Secret>), String> {
    let id = &task["id"];
    let call = |method: &'static str, payload| host.client.call(method, payload);
    let edit = match change {
        TaskChange::RunNow => {
            run_now(&host.client, task).await?;
            return Ok((Changed::Fields(Map::new()), None));
        }
        TaskChange::Delete => {
            call("scheduledTasks.delete", json!({"id": id})).await?;
            return Ok((Changed::Removed, None));
        }
        TaskChange::Enabled(enabled) => {
            let payload = json!({"id": id, "enabled": enabled});
            call("scheduledTasks.setEnabled", payload).await?;
            let fields = Map::from_iter([("enabled".to_owned(), json!(enabled))]);
            return Ok((Changed::Fields(fields), None));
        }
        TaskChange::Delivery(delivery) => TaskEdit {
            delivery: Some(delivery),
            ..TaskEdit::default()
        },
        TaskChange::Edit(edit) => *edit,
    };
    let touched = touched(task, edit)?;
    if touched.is_empty() {
        return Ok((Changed::Fields(Map::new()), None));
    }
    let saved = &save(&host.client, edited(task, &touched)).await?;
    let address = if task["schedule"]["type"] == "webhook" {
        None
    } else {
        host.webhook_address(saved).await
    };
    Ok((Changed::saved(touched, saved), address))
}

pub(crate) fn touched(task: &Value, edit: TaskEdit) -> Result<Map<String, Value>, String> {
    let kept = routine(task);
    let continues = match edit.destination {
        Some(destination) => destination == TaskDestination::Continue,
        None => kept.as_ref().is_some_and(|kept| kept.delivery.is_some()),
    };
    if edit.delivery.is_some() && !continues {
        return Err("Each run of this task starts anew, so it has no delivery.".to_owned());
    }
    let schedule = edit.schedule.map(|schedule| match &kept {
        Some(kept) if kept.schedule == schedule => task["schedule"].clone(),
        _ => webhook::schedule(&schedule, None),
    });
    let kind = &schedule.as_ref().unwrap_or(&task["schedule"])["type"];
    if (edit.filters.is_some() || edit.signature.is_some()) && kind != "webhook" {
        return Err("Only a webhook task has filters and a signature.".to_owned());
    }
    Ok([
        ("title", edit.title.map(Value::from)),
        ("prompt", edit.prompt.map(Value::from)),
        ("schedule", schedule),
        ("filters", edit.filters.as_deref().map(webhook::filters)),
        ("signature", edit.signature.map(|edit| edit.to_t3())),
        ("sendMode", edit.delivery.map(|to| to.mode().into())),
        ("projectId", edit.project.map(Value::from)),
        ("threadMode", edit.destination.map(|to| to.mode().into())),
        ("workspaceStrategy", edit.workspace.map(|to| to.to_t3())),
        ("modelSelection", edit.model.map(|to| to.to_t3())),
        ("runtimeMode", edit.permissions.map(|to| to.mode().into())),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_owned(), value?)))
    .collect())
}

pub(crate) fn edited(task: &Value, touched: &Map<String, Value>) -> Value {
    let mut copy = routine_copy(task);
    for key in ["threadId", "threadMode"] {
        if let Some(value) = task.get(key) {
            copy[key] = value.clone();
        }
    }
    set(&mut copy, touched);
    let leaves = copy["projectId"] != task["projectId"]
        || copy["threadMode"] == "new_thread"
        || task["threadMode"] == "new_thread";
    if leaves && !task["threadId"].is_null() {
        copy["threadId"] = Value::Null;
        copy["unbindThread"] = json!(true);
    }
    copy["requireExisting"] = json!(true);
    copy
}
