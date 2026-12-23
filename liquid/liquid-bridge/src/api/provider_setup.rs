use meta_harness_core::{InstanceChange, NewInstance, from_visible};
use tokio::sync::watch;

use crate::api::session::{AgentHost, RUNTIME, run};
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::state::locked;
use crate::stream::{attach_results, follow_watch, reconnect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSetupNeed {
    Install,
    SignIn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSetupOffer {
    pub installed: bool,
    pub signed_in: bool,
    pub can_install: bool,
    pub can_sign_in: bool,
    pub missing: Option<BridgeSetupNeed>,
    pub install_command: Option<String>,
    pub sign_in_command: Option<String>,
    pub docs: Option<String>,
    pub can_sign_out: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeInstallPhase {
    Idle,
    Downloading,
    Extracting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderInstall {
    pub phase: BridgeInstallPhase,
    pub operation: Option<String>,
    pub downloaded_bytes: i64,
    pub total_bytes: Option<i64>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSignInPhase {
    Idle,
    Starting,
    Waiting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSignInMethod {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSignInStepKind {
    Browser,
    DeviceCode,
    Typed,
    UnsafeLink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePastedBack {
    Code,
    Address,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeSignInStep {
    pub kind: BridgeSignInStepKind,
    pub id: Option<String>,
    pub url: Option<String>,
    pub code: Option<String>,
    pub consent: bool,
    pub paste: Option<BridgePastedBack>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeSignInCode {
    pub flow: String,
    pub step: String,
    pub asked: BridgePastedBack,
    pub pasted: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeProviderSignIn {
    pub phase: BridgeSignInPhase,
    pub flow: Option<String>,
    pub message: Option<String>,
    pub methods: Vec<BridgeSignInMethod>,
    pub step: Option<BridgeSignInStep>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeProviderSetup {
    pub install: Option<BridgeProviderInstall>,
    pub sign_in: Option<BridgeProviderSignIn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNewProvider {
    pub instance: String,
    pub driver: String,
    pub name: Option<String>,
    pub home: Option<String>,
    pub shadow_home: Option<String>,
}

impl AgentHost {
    pub fn provider_setup(
        &self,
        instance: String,
        sink: StreamSink<BridgeProviderSetup>,
    ) -> Result<(), String> {
        attach_results(sink, |deliver| self.provider_setup_with(instance, deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn provider_setup_with(
        &self,
        instance: String,
        mut deliver: impl FnMut(Result<BridgeProviderSetup, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let host = self.host.clone();
        let (latest, mut ended) = watch::channel(());
        locked(&self.provider_setups).insert(instance.clone(), latest);
        let followed = self.provider_setups.clone();
        RUNTIME.spawn(async move {
            let open = || host.provider_setup(&instance);
            match reconnect(&mut ended, open).await {
                None => {}
                Some(Err(error)) => {
                    deliver(Err(error));
                }
                Some(Ok(watch)) => {
                    if deliver(Ok(watch.current().mirror())) {
                        let show = |setup| deliver(Ok(Mirror::mirror(setup)));
                        follow_watch(watch, &mut ended, open, show).await;
                    }
                }
            }
            drop(ended);
            locked(&followed).retain(|_, latest| latest.receiver_count() > 0);
        });
        Ok(())
    }

    pub fn provider_setup_stop(&self, instance: String) {
        locked(&self.provider_setups).remove(&instance);
    }

    pub fn install_provider(&self, instance: String) -> Result<(), String> {
        run(self.host.install_provider(&instance))
    }

    pub fn cancel_install(&self, instance: String, operation: String) -> Result<(), String> {
        run(self.host.cancel_install(&instance, &operation))
    }

    pub fn start_sign_in(&self, instance: String, method: Option<String>) -> Result<(), String> {
        run(self.host.start_sign_in(&instance, method.as_deref()))
    }

    pub fn accept_sign_in(
        &self,
        instance: String,
        flow: String,
        step: String,
    ) -> Result<(), String> {
        run(self.host.accept_sign_in(&instance, &flow, &step))
    }

    pub fn finish_sign_in(&self, instance: String, code: BridgeSignInCode) -> Result<(), String> {
        run(self.host.finish_sign_in(&instance, code.into()))
    }

    pub fn cancel_sign_in(&self, instance: String, flow: String) -> Result<(), String> {
        run(self.host.cancel_sign_in(&instance, &flow))
    }

    pub fn sign_out(&self, instance: String) -> Result<(), String> {
        run(self.host.sign_out(&instance))
    }

    pub fn add_provider(&self, provider: BridgeNewProvider) -> Result<(), String> {
        let change = InstanceChange::Add(NewInstance {
            driver: provider.driver,
            name: provider.name,
            home: provider.home,
            shadow_home: provider.shadow_home,
        });
        run(self.host.change_provider(&provider.instance, change))
    }

    pub fn remove_provider(&self, instance: String) -> Result<(), String> {
        run(self.host.change_provider(&instance, InstanceChange::Remove))
    }

    pub fn set_provider_enabled(&self, instance: String, enabled: bool) -> Result<(), String> {
        let change = InstanceChange::Enable(enabled);
        run(self.host.change_provider(&instance, change))
    }

    pub fn add_provider_model(&self, instance: String, model: String) -> Result<(), String> {
        let change = InstanceChange::AddModel(model);
        run(self.host.change_provider(&instance, change))
    }

    pub fn remove_provider_model(&self, instance: String, model: String) -> Result<(), String> {
        let change = InstanceChange::RemoveModel(from_visible(&model));
        run(self.host.change_provider(&instance, change))
    }

    pub fn unused_home_read(&self, instance: String) -> Result<(), String> {
        run(self
            .host
            .change_provider(&instance, InstanceChange::UnusedHomeRead))
    }
}
