use meta_harness_core::{
    InstallPhase, PastedBack, ProviderInstall, ProviderSetup, ProviderSignIn, Secret, SetupNeed,
    SetupOffer, SignInCode, SignInMethod, SignInPhase, SignInStep,
};

use super::visible::Visible;
use super::{Mirror, fitting, mirrors, same_kinds};
use crate::api::provider_setup::{
    BridgeInstallPhase, BridgePastedBack, BridgeProviderInstall, BridgeProviderSetup,
    BridgeProviderSignIn, BridgeSetupNeed, BridgeSetupOffer, BridgeSignInCode, BridgeSignInMethod,
    BridgeSignInPhase, BridgeSignInStep, BridgeSignInStepKind,
};

same_kinds! {
    BridgeSetupNeed = SetupNeed { Install, SignIn }
    BridgePastedBack = PastedBack { Code, Address }
    BridgeInstallPhase = InstallPhase {
        Idle, Downloading, Extracting, Verifying, Succeeded, Failed, Cancelled,
    }
    BridgeSignInPhase = SignInPhase {
        Idle, Starting, Waiting, Verifying, Succeeded, Failed, Cancelled,
    }
}

mirrors! {
    (offer: SetupOffer) -> BridgeSetupOffer {
        installed, signed_in, can_install, can_sign_in, missing, install_command,
        sign_in_command, docs: offer.docs.name(), can_sign_out,
    }
    (install: ProviderInstall) -> BridgeProviderInstall {
        phase, operation, downloaded_bytes, total_bytes: fitting(install.total_bytes),
        message: install.message.lines(),
    }
    (method: SignInMethod) -> BridgeSignInMethod {
        id, name: method.name.name(), description: method.description.lines(),
    }
    (sign_in: ProviderSignIn) -> BridgeProviderSignIn {
        phase, flow, message: sign_in.message.lines(), methods, step,
    }
    (setup: ProviderSetup) -> BridgeProviderSetup { install, sign_in }
}

impl Mirror<BridgeSignInStep> for SignInStep {
    fn mirror(self) -> BridgeSignInStep {
        let bare = |kind| BridgeSignInStep {
            kind,
            id: None,
            url: None,
            code: None,
            consent: false,
            paste: None,
        };
        match self {
            Self::Browser {
                id,
                url,
                consent,
                paste,
            } => BridgeSignInStep {
                id: Some(id),
                url: Some((*url).to_owned()),
                consent,
                paste: paste.mirror(),
                ..bare(BridgeSignInStepKind::Browser)
            },
            Self::DeviceCode { url, code } => BridgeSignInStep {
                url: Some((*url).to_owned()),
                code: Some((*code).to_owned().name()),
                ..bare(BridgeSignInStepKind::DeviceCode)
            },
            Self::Typed => bare(BridgeSignInStepKind::Typed),
            Self::UnsafeLink => bare(BridgeSignInStepKind::UnsafeLink),
        }
    }
}

impl From<BridgeSignInCode> for SignInCode {
    fn from(code: BridgeSignInCode) -> Self {
        Self {
            flow: code.flow,
            step: code.step,
            asked: code.asked.mirror(),
            pasted: Secret::from(code.pasted),
        }
    }
}
