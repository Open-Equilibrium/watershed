use meta_harness_core::{TaskChange, TaskEdit, from_visible};

use crate::api::details::{BridgeAutomation, BridgeDelivery, BridgeSchedule};
use crate::api::session::{AgentHost, RUNTIME, run};
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::stream::{attach_results, reconnect, until_ended};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeScheduledTask {
    pub automation: BridgeAutomation,
    pub prompt: String,
    pub thread: Option<String>,
    pub failure: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTaskEdit {
    pub title: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<BridgeSchedule>,
    pub delivery: Option<BridgeDelivery>,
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
        })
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

    pub fn run_scheduled_task(&self, id: String) -> Result<(), String> {
        self.change_task(&id, TaskChange::RunNow)
    }

    pub fn set_scheduled_task_enabled(&self, id: String, enabled: bool) -> Result<(), String> {
        self.change_task(&id, TaskChange::Enabled(enabled))
    }

    pub fn set_scheduled_task_delivery(
        &self,
        id: String,
        delivery: BridgeDelivery,
    ) -> Result<(), String> {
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
        run(self
            .host
            .change_task(&id, TaskChange::Edit(edit.to_core()?)))
    }

    fn change_task(&self, id: &str, change: TaskChange) -> Result<(), String> {
        run(self.host.change_task(id, change)).map(|_| ())
    }
}
