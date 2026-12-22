use meta_harness_core::{
    InstallPhase, PastedBack, ProviderInstall, ProviderSetup, ProviderSignIn, SetupNeed,
    SetupOffer, SignInMethod, SignInPhase, SignInStep,
};

use crate::api::provider_setup::{
    BridgeInstallPhase, BridgePastedBack, BridgeProviderSetup, BridgeSetupNeed, BridgeSetupOffer,
    BridgeSignInPhase, BridgeSignInStepKind,
};
use crate::mirror::Mirror;

fn waiting(step: SignInStep) -> ProviderSetup {
    ProviderSetup {
        install: Some(ProviderInstall {
            phase: InstallPhase::Failed,
            operation: Some("op".into()),
            downloaded_bytes: 5,
            total_bytes: Some(9),
            message: Some("No\u{202e} network".into()),
        }),
        sign_in: Some(ProviderSignIn {
            phase: SignInPhase::Waiting,
            flow: Some("flow".into()),
            message: None,
            methods: vec![SignInMethod {
                id: "sso".into(),
                name: "Single\u{202e} sign-on".into(),
                description: None,
            }],
            step: Some(step),
        }),
    }
}

#[test]
fn a_provider_setup_keeps_its_link_and_code_and_shows_hidden_characters() {
    let shown: BridgeProviderSetup = waiting(SignInStep::DeviceCode {
        url: "https://auth.example/device".to_owned().into(),
        code: "AB\u{202e}CD".to_owned().into(),
    })
    .mirror();
    let install = shown.install.unwrap();
    assert!(install.phase == BridgeInstallPhase::Failed);
    assert_eq!(
        (install.downloaded_bytes, install.total_bytes),
        (5, Some(9))
    );
    assert_eq!(install.message.as_deref(), Some("No<U+202E> network"));
    let sign_in = shown.sign_in.unwrap();
    assert!(sign_in.phase == BridgeSignInPhase::Waiting);
    assert_eq!(sign_in.methods[0].name, "Single<U+202E> sign-on");
    let step = sign_in.step.unwrap();
    assert!(step.kind == BridgeSignInStepKind::DeviceCode);
    assert_eq!(step.url.as_deref(), Some("https://auth.example/device"));
    assert_eq!(step.code.as_deref(), Some("AB<U+202E>CD"));

    for (consent, paste, shown_paste) in [
        (true, None, None),
        (false, Some(PastedBack::Code), Some(BridgePastedBack::Code)),
        (
            false,
            Some(PastedBack::Address),
            Some(BridgePastedBack::Address),
        ),
    ] {
        let shown: BridgeProviderSetup = waiting(SignInStep::Browser {
            id: "step".into(),
            url: "https://auth.example/".to_owned().into(),
            consent,
            paste,
        })
        .mirror();
        let step = shown.sign_in.unwrap().step.unwrap();
        assert!(step.kind == BridgeSignInStepKind::Browser);
        assert_eq!(step.consent, consent);
        assert!(step.paste == shown_paste);
        assert_eq!(step.id.as_deref(), Some("step"));
        assert_eq!(step.url.as_deref(), Some("https://auth.example/"));
    }

    for (step, kind) in [
        (SignInStep::Typed, BridgeSignInStepKind::Typed),
        (SignInStep::UnsafeLink, BridgeSignInStepKind::UnsafeLink),
    ] {
        let shown: BridgeProviderSetup = waiting(step).mirror();
        let step = shown.sign_in.unwrap().step.unwrap();
        assert!(step.kind == kind && step.url.is_none() && step.code.is_none());
    }
}

#[test]
fn a_provider_says_what_its_setup_lacks() {
    let offer: BridgeSetupOffer = SetupOffer {
        installed: false,
        signed_in: false,
        can_install: true,
        can_sign_in: true,
        missing: Some(SetupNeed::Install),
        install_command: Some("install it".into()),
        sign_in_command: None,
        docs: Some("https://docs.example/".into()),
        can_sign_out: true,
    }
    .mirror();
    assert!(offer.can_sign_out && !offer.signed_in);
    assert_eq!(offer.missing, Some(BridgeSetupNeed::Install));
    assert_eq!(offer.install_command.as_deref(), Some("install it"));
}
