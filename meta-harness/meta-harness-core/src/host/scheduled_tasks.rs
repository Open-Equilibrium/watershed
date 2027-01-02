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
use crate::t3::answer::each;
use crate::t3::{Client, Watch};
use crate::thread::details::routine;
use crate::util::echoes;
use crate::{Automation, Delivery, ModelChoice, Permissions, Schedule, ShownName};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ScheduledTask {
    pub automation: Automation,
    pub prompt: String,
    pub thread: Option<String>,
    pub failure: Option<String>,
    pub setup: Option<TaskSetup>,
    pub webhook: Option<WebhookSettings>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct ScheduledTasks {
    pub time_zone: Option<String>,
    pub tasks: Vec<ScheduledTask>,
    pub may_miss: Vec<MissingRoutines>,
    pub waiting: Vec<WaitingRoutine>,
    pub outside: usize,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct WaitingRoutine {
    pub agent: String,
    pub arrived: crate::ArrivedRoutine,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct MissingRoutines {
    pub agent: String,
    pub title: ShownName,
    pub unfinished: bool,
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

pub(crate) fn task_zone(list: &Value) -> Option<String> {
    let name = list["timeZone"].as_str()?;
    jiff::tz::TimeZone::get(name)
        .ok()?
        .iana_name()
        .map(str::to_owned)
}

pub fn zoned_task_time(zone: &str, value: &str, to_host: bool) -> Option<String> {
    let zone = jiff::tz::TimeZone::get(zone).ok()?;
    let format = "%Y-%m-%d %H:%M";
    if to_host {
        let at = value.parse::<jiff::Timestamp>().ok()?;
        return Some(zone.to_datetime(at).strftime(format).to_string());
    }
    let wall = jiff::civil::DateTime::strptime(format, value).ok()?;
    let at = zone.to_ambiguous_zoned_datetime(wall).unambiguous().ok()?;
    Some(at.strftime("%Y-%m-%dT%H:%M:00%:z").to_string())
}

pub(crate) fn tasks(list: &Value) -> Result<&[Value], String> {
    let tasks = list["tasks"].as_array().ok_or("T3 sent no task list.")?;
    let mut ids = std::collections::HashSet::with_capacity(tasks.len());
    for task in tasks {
        let id = task["id"].as_str().ok_or("T3 sent an unidentified task.")?;
        if id.is_empty() || id.trim() != id || !ids.insert(id) {
            return Err("T3 sent an invalid or duplicate task ID.".into());
        }
    }
    Ok(tasks)
}

impl Host {
    pub async fn watch_scheduled_tasks(&self) -> Result<Watch<ScheduledTasks>, String> {
        let stream = self
            .client
            .stream("scheduledTasks.subscribe", json!({}))
            .await?;
        Watch::follow(stream, |list| {
            let tasks = tasks(list).ok()?.iter();
            Some(ScheduledTasks {
                time_zone: task_zone(list),
                tasks: tasks.filter_map(scheduled_task).collect(),
                may_miss: Vec::new(),
                waiting: Vec::new(),
                outside: 0,
            })
        })
        .await
    }

    pub async fn add_task(&self, task: &NewTask) -> Result<AddedRoutine, String> {
        let saved = create(&self.client, task.to_t3()).await?;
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

const OVERWRITTEN: &str =
    "T3 changed another scheduled task with this id instead of creating one. Check that task.";

pub(crate) async fn create(client: &Client, task: Value) -> Result<Value, String> {
    let saved = save(client, task).await?;
    if saved["createdAt"] != saved["updatedAt"] {
        return Err(OVERWRITTEN.into());
    }
    Ok(saved)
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

pub(crate) fn check_replay(saved: &Value, request: &Value) -> Result<(), String> {
    let mismatch = "This task already exists. Edit the existing scheduled task to make changes.";
    let saved = scheduled_task(saved).ok_or(mismatch)?;
    let wanted = scheduled_task(request).ok_or(mismatch)?;
    let mut setup = wanted.setup.ok_or(mismatch)?;
    let current = saved.setup.ok_or(mismatch)?;
    setup.permissions = current.permissions;
    if request["schedule"]["signature"]["secret"].is_null()
        && saved.automation.title == wanted.automation.title
        && saved.prompt == wanted.prompt
        && saved.automation.schedule == wanted.automation.schedule
        && saved.automation.delivery == wanted.automation.delivery
        && saved.webhook == wanted.webhook
        && current == setup
    {
        Ok(())
    } else {
        Err(mismatch.into())
    }
}

pub(crate) fn find(list: &Value, id: &str) -> Result<Value, String> {
    each(&list["tasks"])
        .find(|task| task["id"] == id)
        .cloned()
        .ok_or_else(|| "This scheduled task no longer exists.".to_owned())
}

pub const TASK_CHANGED: &str = "This task is no longer available.";
pub const TASK_UNAVAILABLE: &str = "This Automation is unavailable in Liquid.";

pub(crate) fn same<'a>(list: &'a Value, identity: (&str, &str)) -> Result<&'a Value, &'static str> {
    each(&list["tasks"])
        .find(|task| crate::agents::routine_identity(task) == Some(identity))
        .ok_or(TASK_CHANGED)
}

pub(crate) type Allowed<'a> = &'a (dyn Fn(&Value) -> Result<(), String> + Sync);

pub(crate) fn created<'a>(
    list: &'a Value,
    identity: (&str, &str),
    thread: &Value,
    allowed: Allowed,
) -> Result<&'a Value, String> {
    let task = same(list, identity)?;
    if task["threadId"] != *thread {
        return Err(TASK_CHANGED.into());
    }
    allowed(task)?;
    Ok(task)
}

pub(crate) fn unreplaced(saved: &Value, identity: (&str, &str)) -> Result<(), String> {
    match crate::agents::routine_identity(saved) == Some(identity) {
        true => Ok(()),
        false => Err(TASK_CHANGED.into()),
    }
}

pub(crate) async fn set_enabled(client: &Client, task: &Value, on: bool) -> Result<(), String> {
    let identity = crate::agents::routine_identity(task).ok_or(TASK_CHANGED)?;
    let payload = json!({"id": identity.0, "enabled": on});
    let answer = client.call("scheduledTasks.setEnabled", payload).await?;
    unreplaced(&answer["task"], identity)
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

pub(crate) async fn run_now(
    client: &Client,
    task: &Value,
    allowed: Allowed<'_>,
) -> Result<(), String> {
    let shell = client.shell().await?;
    let mut threads = each(&shell["snapshot"]["threads"]);
    let bound = threads.find(|thread| thread["id"] == task["threadId"]);
    let instance = &bound.unwrap_or(task)["modelSelection"]["instanceId"];
    let using = client.using(instance.as_str().unwrap_or_default()).await?;
    let identity = crate::agents::routine_identity(task).ok_or(TASK_CHANGED)?;
    let list = crate::thread::details::checked_task_list(client).await?;
    created(&list, identity, &task["threadId"], allowed)?;
    let run = using.call("scheduledTasks.runNow", json!({"id": task["id"]}));
    unreplaced(&run.await?["task"], identity)
}

pub(crate) async fn change(
    host: &Host,
    task: &Value,
    change: TaskChange,
    allowed: Allowed<'_>,
) -> Result<(Changed, Option<Secret>), String> {
    let identity = crate::agents::routine_identity(task).ok_or(TASK_CHANGED)?;
    let edit = match change {
        TaskChange::RunNow => {
            run_now(&host.client, task, allowed).await?;
            return Ok((Changed::Fields(Map::new()), None));
        }
        TaskChange::Delete => {
            let payload = json!({"id": identity.0});
            host.client.call("scheduledTasks.delete", payload).await?;
            return Ok((Changed::Removed, None));
        }
        TaskChange::Enabled(enabled) => {
            set_enabled(&host.client, task, enabled).await?;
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
    unreplaced(saved, identity)?;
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
