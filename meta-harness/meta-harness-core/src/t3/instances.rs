use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::watch;

use super::client::{Client, with_id};
use crate::thread_state::works_on;

const NEEDS_INSTANCE: [&str; 9] = [
    "checkpoint.rollback",
    "message.dispatch",
    "orchestration.launchThread",
    "prepared-run.retry",
    "provider.mcpSignIn.start",
    "queued-message.promote-to-steer",
    "queued-run.start",
    "scheduledTasks.runNow",
    "thread.model-selection.set",
];

pub(super) fn check_free(tag: &str, payload: &Value) -> Result<(), String> {
    let named = [Some(tag), payload["type"].as_str()];
    match named
        .into_iter()
        .flatten()
        .find(|call| NEEDS_INSTANCE.contains(call))
    {
        Some(call) => Err(format!(
            "{call} works on a provider instance, so it must hold that instance."
        )),
        None => Ok(()),
    }
}

#[derive(Default)]
pub(super) struct Instances(watch::Sender<BTreeMap<String, Instance>>);

#[derive(Default)]
struct Instance {
    calls: usize,
    moving: bool,
}

impl Instances {
    fn change(&self, instance: &str, change: impl FnOnce(&mut Instance) -> bool) -> bool {
        self.0.send_if_modified(|instances| {
            let instance = instances.entry(instance.to_owned()).or_default();
            change(instance)
        })
    }
}

pub(crate) struct Using {
    client: Client,
    instance: String,
}

impl Using {
    pub(crate) async fn call(&self, tag: &str, payload: Value) -> Result<Value, String> {
        self.client.send(tag, payload).await
    }

    pub(crate) async fn command(&self, tag: &str, payload: Value) -> Result<(), String> {
        self.call(tag, with_id(payload)).await.map(drop)
    }

    pub(crate) async fn dispatch(&self, command: Value) -> Result<(), String> {
        self.command("orchestration.dispatchCommand", command).await
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        self.client.instances.change(&self.instance, |instance| {
            instance.calls -= 1;
            true
        });
    }
}

pub(crate) struct Moving {
    instances: Arc<Instances>,
    instance: String,
}

impl Drop for Moving {
    fn drop(&mut self) {
        self.instances.change(&self.instance, |instance| {
            instance.moving = false;
            true
        });
    }
}

impl Client {
    pub(crate) async fn using(&self, instance: &str) -> Result<Using, String> {
        self.once_free(instance, |instance| {
            let free = !instance.moving;
            instance.calls += usize::from(free);
            free
        })
        .await?;
        Ok(Using {
            client: self.clone(),
            instance: instance.to_owned(),
        })
    }

    pub(crate) async fn moving(&self, instance: &str) -> Result<Option<Moving>, String> {
        self.once_free(instance, |instance| {
            !std::mem::replace(&mut instance.moving, true)
        })
        .await?;
        let moving = Moving {
            instances: self.instances.clone(),
            instance: instance.to_owned(),
        };
        self.once_free(instance, |instance| instance.calls == 0)
            .await?;
        let shell = self.shell_from_now().await?;
        Ok((!works_on(&shell, instance)).then_some(moving))
    }

    async fn once_free(
        &self,
        instance: &str,
        mut take: impl FnMut(&mut Instance) -> bool,
    ) -> Result<(), String> {
        let mut changed = self.instances.0.subscribe();
        while !self.instances.change(instance, &mut take) {
            tokio::select! {
                _ = changed.changed() => {}
                () = self.gone() => return self.open(),
            }
        }
        Ok(())
    }
}
