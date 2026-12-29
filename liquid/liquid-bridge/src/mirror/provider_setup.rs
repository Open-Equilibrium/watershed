use meta_harness_core::{
    PastedBack, ProviderSetup, ProviderSignIn, Secret, SignInCode, SignInMethod, SignInPhase,
    SignInStep,
};

use super::visible::Visible;
use super::{Mirror, mirrors, same_kinds};
use crate::api::provider_setup::{
    BridgePastedBack, BridgeProviderSetup, BridgeProviderSignIn, BridgeSignInCode,
    BridgeSignInMethod, BridgeSignInPhase, BridgeSignInStep, BridgeSignInStepKind,
};

same_kinds! {
    BridgePastedBack = PastedBack { Code, Address }
    BridgeSignInPhase = SignInPhase {
        Idle, Starting, Waiting, Verifying, Succeeded, Failed, Cancelled,
    }
}

mirrors! {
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
