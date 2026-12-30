use meta_harness_core::{
    NewTask, SignatureEdit, TaskChange, TaskDestination, TaskEdit, TaskProject, TaskSetup,
    TaskWorkspace, WebhookDelivery, WebhookFilter, WebhookSignature, from_visible,
    remote::answer_lost,
};

use crate::api::agents::BridgeAddedRoutine;
use crate::api::details::{BridgeAutomation, BridgeDelivery, BridgeSchedule};
use crate::api::session::{
    AgentHost, BridgeModelChoice, BridgePermissions, BridgeSecretValue, RUNTIME, run,
};
use crate::convert;
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::stream::{attach_results, reconnect, until_ended};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeScheduledTask {
    pub automation: BridgeAutomation,
    pub prompt: String,
    pub thread: Option<String>,
    pub failure: Option<String>,
    pub setup: Option<BridgeTaskSetup>,
    pub webhook: Option<BridgeWebhookSettings>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTaskWorkspace {
    pub base: Option<String>,
    pub from_origin: bool,
    pub path: Option<String>,
}

impl BridgeTaskWorkspace {
    fn to_core(&self) -> TaskWorkspace {
        match (&self.base, &self.path) {
            (Some(base), _) => TaskWorkspace::NewWorktree {
                base: base.clone(),
                from_origin: self.from_origin,
            },
            (None, Some(path)) => TaskWorkspace::Worktree { path: path.clone() },
            (None, None) => TaskWorkspace::Checkout,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTaskSetup {
    pub project: String,
    pub destination: TaskDestination,
    pub workspace: BridgeTaskWorkspace,
    pub model: BridgeModelChoice,
    pub permissions: BridgePermissions,
}

impl BridgeTaskSetup {
    fn into_core(self) -> Result<TaskSetup, String> {
        Ok(TaskSetup {
            workspace: self.workspace.to_core(),
            project: self.project,
            destination: self.destination,
            model: convert::to_model_choice(self.model)?,
            permissions: self.permissions.for_creation()?,
        })
    }
}

fn filters(filters: &[WebhookFilter]) -> Vec<WebhookFilter> {
    let written = |shown: &str| from_visible(shown).into();
    let filter = |shown: &WebhookFilter| WebhookFilter {
        path: written(&shown.path),
        test: shown.test,
        values: shown.values.iter().map(|value| written(value)).collect(),
    };
    filters.iter().map(filter).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWebhookSignature {
    pub header: String,
    pub encoding: String,
    pub prefix: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSignatureEdit {
    pub check: Option<BridgeWebhookSignature>,
    pub secret: Option<BridgeSecretValue>,
}

impl BridgeSignatureEdit {
    pub(crate) fn to_core(&self) -> SignatureEdit {
        let Some(check) = &self.check else {
            return SignatureEdit::Remove;
        };
        SignatureEdit::Check {
            signature: WebhookSignature {
                header: from_visible(&check.header),
                encoding: check.encoding.clone(),
                prefix: from_visible(&check.prefix),
            },
            secret: (self.secret.as_ref()).map(|secret| secret.value.clone().into()),
        }
    }
}

pub(crate) fn told_if_lost(error: String, secret: bool) -> String {
    if secret && answer_lost(&error) {
        "it is unknown whether the signing secret was saved, since the connection closed before an \
         answer came. Save again to be sure."
            .to_owned()
    } else {
        error
    }
}

fn enters_secret(signature: &Option<BridgeSignatureEdit>) -> bool {
    signature.as_ref().is_some_and(|edit| edit.secret.is_some())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWebhookSettings {
    pub signature: Option<BridgeWebhookSignature>,
    pub filters: Vec<WebhookFilter>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeWebhookHeader {
    pub name: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeWebhookRequest {
    pub delivery: WebhookDelivery,
    pub query: String,
    pub headers: Vec<BridgeWebhookHeader>,
    pub body: String,
    pub truncated: bool,
    pub prompt: Option<String>,
}

impl std::fmt::Debug for BridgeWebhookRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeWebhookRequest")
            .field("delivery", &self.delivery)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNewTask {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub schedule: BridgeSchedule,
    pub delivery: BridgeDelivery,
    pub filters: Vec<WebhookFilter>,
    pub signature: Option<BridgeSignatureEdit>,
    pub setup: BridgeTaskSetup,
}

impl BridgeNewTask {
    fn into_core(self) -> Result<NewTask, String> {
        Ok(NewTask {
            id: Some(self.id),
            title: self.title,
            prompt: self.prompt,
            schedule: self.schedule.to_core()?,
            delivery: self.delivery.mirror(),
            filters: filters(&self.filters),
            signature: self.signature.as_ref().map(BridgeSignatureEdit::to_core),
            setup: self.setup.into_core()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTaskEdit {
    pub title: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<BridgeSchedule>,
    pub delivery: Option<BridgeDelivery>,
    pub filters: Option<Vec<WebhookFilter>>,
    pub signature: Option<BridgeSignatureEdit>,
    pub project: Option<String>,
    pub destination: Option<TaskDestination>,
    pub workspace: Option<BridgeTaskWorkspace>,
    pub model: Option<BridgeModelChoice>,
    pub permissions: Option<BridgePermissions>,
}

impl BridgeTaskEdit {
    pub(crate) fn to_core(&self) -> Result<TaskEdit, String> {
        Ok(TaskEdit {
            title: self.title.as_deref().map(from_visible),
            prompt: self.prompt.as_deref().map(from_visible),
            schedule: self
                .schedule
                .as_ref()
                .map(BridgeSchedule::to_core)
                .transpose()?,
            delivery: self.delivery.mirror(),
            filters: self.filters.as_deref().map(filters),
            signature: self.signature.as_ref().map(BridgeSignatureEdit::to_core),
            project: self.project.clone(),
            destination: self.destination,
            workspace: self.workspace.as_ref().map(BridgeTaskWorkspace::to_core),
            model: self
                .model
                .clone()
                .map(convert::to_model_choice)
                .transpose()?,
            permissions: None,
        })
    }
}

pub(crate) fn require_task_access(task: &meta_harness_core::Automation) -> Result<(), String> {
    if task.runtime_mode == "full-access" {
        Ok(())
    } else {
        Err("The host operator must confirm Full Access for this task in T3 Code.".into())
    }
}

impl AgentHost {
    pub fn scheduled_tasks(
        &self,
        sink: StreamSink<Vec<BridgeScheduledTask>>,
    ) -> Result<(), String> {
        attach_results(sink, |deliver| self.scheduled_tasks_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn scheduled_tasks_with(
        &self,
        mut deliver: impl FnMut(Result<Vec<BridgeScheduledTask>, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let host = self.host.clone();
        let mut ended = self.scheduled_tasks.replace();
        RUNTIME.spawn(async move {
            while let Some(opened) = reconnect(&mut ended, || host.watch_scheduled_tasks()).await {
                let mut watch = match opened {
                    Ok(watch) => watch,
                    Err(error) => {
                        deliver(Err(error));
                        return;
                    }
                };
                let mut shown = Some(watch.current());
                while let Some(tasks) = shown {
                    if !deliver(Ok(tasks.mirror())) {
                        return;
                    }
                    let Some(next) = until_ended(&mut ended, watch.changed()).await else {
                        return;
                    };
                    shown = next;
                }
            }
        });
        Ok(())
    }

    pub fn scheduled_tasks_stop(&self) {
        self.scheduled_tasks.stop();
    }

    fn check_task(&self, id: &str) -> Result<(), String> {
        let tasks = run(self.host.watch_scheduled_tasks())?.current();
        let task = tasks
            .iter()
            .find(|task| task.automation.id == id)
            .ok_or("This scheduled task is no longer available.")?;
        require_task_access(&task.automation)?;
        if let Some(thread) = &task.thread {
            let listed = self
                .threads()?
                .into_iter()
                .find(|entry| &entry.thread.id == thread)
                .ok_or("This scheduled thread is no longer available.")?;
            self.project(listed.root)?
                .open(thread.clone())?
                .require_full_access()?;
        }
        Ok(())
    }

    pub fn run_scheduled_task(&self, id: String) -> Result<(), String> {
        self.check_task(&id)?;
        self.change_task(&id, TaskChange::RunNow)
    }

    pub fn set_scheduled_task_enabled(&self, id: String, enabled: bool) -> Result<(), String> {
        if enabled {
            self.check_task(&id)?;
        }
        self.change_task(&id, TaskChange::Enabled(enabled))
    }

    pub fn set_scheduled_task_delivery(
        &self,
        id: String,
        delivery: BridgeDelivery,
    ) -> Result<(), String> {
        self.check_task(&id)?;
        self.change_task(&id, TaskChange::Delivery(delivery.mirror()))
    }

    pub fn delete_scheduled_task(&self, id: String) -> Result<(), String> {
        self.change_task(&id, TaskChange::Delete)
    }

    pub fn edit_scheduled_task(
        &self,
        id: String,
        edit: BridgeTaskEdit,
    ) -> Result<Option<String>, String> {
        self.check_task(&id)?;
        run(self
            .host
            .change_task(&id, TaskChange::Edit(Box::new(edit.to_core()?))))
        .map(Mirror::mirror)
        .map_err(|error| told_if_lost(error, enters_secret(&edit.signature)))
    }

    pub fn add_scheduled_task(&self, task: BridgeNewTask) -> Result<BridgeAddedRoutine, String> {
        let secret = enters_secret(&task.signature);
        run(self.host.add_task(task.into_core()?))
            .map(Mirror::mirror)
            .map_err(|error| told_if_lost(error, secret))
    }

    pub fn scheduled_task_projects(&self) -> Result<Vec<TaskProject>, String> {
        run(self.host.task_projects())
    }

    pub fn scheduled_task_webhook(&self, id: String) -> Result<String, String> {
        run(self.host.task_webhook(&id)).map(Mirror::mirror)
    }

    pub fn renew_scheduled_task_webhook(&self, id: String) -> Result<String, String> {
        self.check_task(&id)?;
        run(self.host.renew_task_webhook(&id)).map(Mirror::mirror)
    }

    pub fn scheduled_task_deliveries(&self, id: String) -> Result<Vec<WebhookDelivery>, String> {
        run(self.host.task_deliveries(&id))
    }

    pub fn scheduled_task_request(
        &self,
        id: String,
        delivery: String,
    ) -> Result<BridgeWebhookRequest, String> {
        run(self.host.task_request(&id, &delivery)).map(Mirror::mirror)
    }

    fn change_task(&self, id: &str, change: TaskChange) -> Result<(), String> {
        run(self.host.change_task(id, change)).map(|_| ())
    }
}
