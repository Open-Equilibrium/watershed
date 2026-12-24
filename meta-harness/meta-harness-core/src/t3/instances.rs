use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::sync::watch;

use super::client::Client;
use crate::thread_state::works_on;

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
    instances: Arc<Instances>,
    instance: String,
}

impl Drop for Using {
    fn drop(&mut self) {
        self.instances.change(&self.instance, |instance| {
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
            instances: self.instances.clone(),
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
