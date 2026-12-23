use super::*;
use meta_harness_core::{
    InstallPhase, InstanceChange, ModelChoice, NewInstance, PastedBack, ProviderSetup,
    ProviderSignIn, SignInCode, SignInPhase, SignInStep, Watch,
};
use std::os::unix::fs::PermissionsExt;

const SIGNED_OUT_CLAUDE: &str = r#"#!/bin/sh
page=https://claude.ai/oauth/authorize
case "$*" in
  "auth status"*)
    [ -f "$CLAUDE_CONFIG_DIR/account" ] && { echo '{"loggedIn": true}'; exit 0; }
    echo '{"loggedIn": false}'; exit 1 ;;
  "auth logout"*) exit 0 ;;
  "auth login"*)
    "$BROWSER" "$page?redirect_uri=http%3A%2F%2Flocalhost%3A54545%2Fcallback"
    echo "$page?code=true"
    read -r code
    [ "$code" = "one#time" ] || exit 1
    echo account > "$CLAUDE_CONFIG_DIR/account" ;;
  *) echo "2.1.200 (Claude Code)" ;;
esac
"#;

pub(super) async fn setup(local: &remote::Host, device: &remote::Host, home: &Path) {
    known_commands(local).await;
    instances(local, home).await;
    let claude = home.join("signed-out-claude");
    std::fs::write(&claude, SIGNED_OUT_CLAUDE).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let instance = json!({"driver": "claudeAgent", "enabled": true,
        "config": {"binaryPath": claude, "homePath": home.join("claude-login")}});
    t3_call(
        home,
        "server.updateSettings",
        json!({"patch": {}, "providerInstanceMutation": {
            "operation": "upsert", "instanceId": "fake", "instance": instance}}),
    )
    .await;
    settle("ready for a sign-in", async || {
        let offer = offer(local, "fake").await?;
        (offer.installed && offer.can_sign_in).then_some(())
    })
    .await;
    sign_in(local, device).await;
    local.sign_out("fake").await.unwrap();
    device.sign_out("fake").await.unwrap();
    let refused = local.install_provider("fake").await;
    assert_refused(refused, "custom executable");
}

async fn offer(host: &remote::Host, instance: &str) -> Option<meta_harness_core::SetupOffer> {
    let statuses = host.provider_statuses().await.unwrap();
    let status = statuses.into_iter().find(|s| s.instance == instance);
    status.and_then(|status| status.setup)
}

async fn known_commands(host: &remote::Host) {
    for instance in ["claudeAgent", "codex", "antigravity"] {
        let command = offer(host, instance).await.unwrap().install_command;
        let Some(command) = command else { continue };
        let known = Command::new("grep")
            .args(["-aqF", &command])
            .arg(t3())
            .status()
            .unwrap();
        assert!(known.success(), "T3 runs another command than {command}");
    }
}

async fn instances(host: &remote::Host, home: &Path) {
    let change = async |change| host.change_provider("pi_second", change).await;
    let new = NewInstance {
        driver: "pi".to_owned(),
        name: Some("Second".to_owned()),
        home: None,
        shadow_home: None,
    };
    change(InstanceChange::Add(new.clone())).await.unwrap();
    assert_refused(change(InstanceChange::Add(new)).await, "already exists");
    change(InstanceChange::AddModel("own-model".to_owned()))
        .await
        .unwrap();
    change(InstanceChange::Enable(false)).await.unwrap();
    let second = async || {
        let statuses = host.provider_statuses().await.unwrap();
        statuses.into_iter().find(|s| s.instance == "pi_second")
    };
    let status = second().await.unwrap();
    assert!(!status.enabled && status.removable);
    assert_eq!(status.custom_models.unwrap(), ["own-model"]);
    change(InstanceChange::Remove).await.unwrap();
    assert_eq!(second().await, None);
    let kept = host.change_provider("codex", InstanceChange::Remove).await;
    assert_refused(kept, "cannot be removed");
    for instance in ["writer", "stand-in"] {
        let config = json!({"homePath": home.join(instance), "binaryPath": home.join("no-codex")});
        let payload = json!({"patch": {}, "providerInstanceMutation": {
            "operation": "upsert", "instanceId": instance,
            "instance": {"driver": "codex", "enabled": true, "config": config}}});
        t3_call(home, "server.updateSettings", payload).await;
    }
    let before = host.text_generation_model().await.unwrap().unwrap();
    let writer = ModelChoice {
        instance: "writer".to_owned(),
        ..before.clone()
    };
    host.set_text_generation_model(&writer).await.unwrap();
    let enable = async |on| {
        let change = InstanceChange::Enable(on);
        host.change_provider("writer", change).await.unwrap();
    };
    for used in [Some(&writer), None] {
        host.set_source_control_writer_model(used).await.unwrap();
        host.set_fallback_model(used).await.unwrap();
        enable(false).await;
        let moved = host.text_generation_model().await.unwrap().unwrap();
        assert_eq!(moved.instance, "stand-in");
        assert_eq!(host.source_control_writer_model().await.unwrap(), None);
        assert_eq!(host.fallback_model().await.unwrap(), None);
        enable(true).await;
        assert_eq!(host.text_generation_model().await.unwrap(), Some(moved));
    }
    host.set_text_generation_model(&before).await.unwrap();
}

async fn until(
    watch: &mut Watch<ProviderSetup>,
    wanted: impl Fn(&ProviderSignIn) -> bool,
) -> ProviderSignIn {
    let mut seen = Vec::new();
    let found = tokio::time::timeout(Duration::from_secs(30), async {
        let mut setup = watch.current();
        loop {
            let sign_in = setup.sign_in.expect("a sign-in");
            seen.push(sign_in.clone());
            if wanted(&sign_in) {
                return sign_in;
            }
            setup = watch.changed().await.expect("the setup goes on");
        }
    })
    .await;
    found.unwrap_or_else(|_| panic!("the sign-in stopped after {seen:?}"))
}

async fn sign_in(local: &remote::Host, device: &remote::Host) {
    let mut here = local.provider_setup("fake").await.unwrap();
    let mut there = device.provider_setup("fake").await.unwrap();
    assert_eq!(here.current().install.unwrap().phase, InstallPhase::Idle);
    let waiting = |sign_in: &ProviderSignIn| sign_in.phase == SignInPhase::Waiting;

    local.start_sign_in("fake", None).await.unwrap();
    let shown = until(&mut here, waiting).await;
    assert!(
        matches!(&shown.step, Some(SignInStep::Browser { url, .. })
            if url.starts_with("https://claude.ai/") && url.contains("localhost")),
        "{shown:?}"
    );
    let other = until(&mut there, waiting).await;
    assert_eq!((other.flow, other.step), (None, None));
    assert_refused(device.start_sign_in("fake", None).await, "another client");
    let flow = shown.flow.unwrap();
    assert_refused(device.cancel_sign_in("fake", &flow).await, "another client");
    assert_refused(device.sign_out("fake").await, "another client");
    local.cancel_sign_in("fake", &flow).await.unwrap();
    until(&mut here, |sign_in| !sign_in.phase.active()).await;

    device.start_sign_in("fake", Some("console")).await.unwrap();
    let shown = until(&mut there, waiting).await;
    let code = Some(PastedBack::Code);
    let Some(SignInStep::Browser { id, paste, .. }) = shown.step else {
        panic!("{:?}", shown.step);
    };
    assert_eq!(paste, code);
    let flow = shown.flow.unwrap();
    let pasted = |text: &str| SignInCode {
        flow: flow.clone(),
        step: id.clone(),
        asked: PastedBack::Code,
        pasted: Secret::from(text.to_owned()),
    };
    let stranger = local.finish_sign_in("fake", pasted("one#time"));
    assert_refused(stranger.await, "another client");
    let finish = |text| device.finish_sign_in("fake", pasted(text));
    assert_refused(finish("one time").await, "claude.ai shows");
    finish("one#time").await.unwrap();
    until(&mut there, |s| s.phase == SignInPhase::Succeeded).await;
    assert!(finish("one#time").await.is_err());
}

pub(super) async fn refused_to_hosts(host: &remote::Host) {
    let refused = "may not make that call";
    assert_refused(host.provider_setup("codex").await.map(|_| ()), refused);
    assert_refused(host.install_provider("codex").await, refused);
    assert_refused(host.cancel_install("codex", "op").await, refused);
    assert_refused(host.start_sign_in("codex", None).await, refused);
    assert_refused(host.accept_sign_in("codex", "f", "s").await, refused);
    let code = SignInCode {
        flow: "f".to_owned(),
        step: "s".to_owned(),
        asked: PastedBack::Code,
        pasted: Secret::from("code".to_owned()),
    };
    assert_refused(host.finish_sign_in("codex", code).await, refused);
    assert_refused(host.cancel_sign_in("codex", "f").await, refused);
    assert_refused(host.sign_out("fake").await, refused);
    let change = InstanceChange::Enable(false);
    assert_refused(host.change_provider("codex", change).await, refused);
}
