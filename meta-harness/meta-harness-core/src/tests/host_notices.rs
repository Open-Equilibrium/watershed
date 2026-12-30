use serde_json::{Value, json};

use crate::host::notices::{after, force_stop_of};
use crate::host::provider_update::{UpdateState, provider_updates};
use crate::{ForceStopEnd, HostNotices};

#[test]
fn a_host_reports_only_what_holds_now() {
    let stalling = json!({"type": "hostPressureUpdated", "payload": {"io": "severe"}});
    let known = after(&HostNotices::default(), &stalling).unwrap();
    let calm = json!({"type": "snapshot", "config": {"providers": [],
        "hostPressure": {"memory": "severe", "macOSMemory": null}}});
    assert_eq!(after(&known, &calm).unwrap().pressure, None);
    let claude = json!({"instanceId": "claude", "driver": "claudeAgent",
        "displayName": "Claude"});
    let listed = json!({"type": "providerStatuses", "payload": {"providers": [claude]}});
    let next = after(&known, &listed).unwrap();
    assert_eq!(next.pressure, known.pressure);
    assert_eq!(&*next.providers[0].name, "Claude");
    let stop = force_stop_of(&json!({"outcome": "releasing"})).unwrap();
    assert_eq!(stop.end, ForceStopEnd::ShuttingDown);
}

#[test]
fn a_provider_update_is_offered_only_when_its_latest_version_works() {
    let provider = |more: Value| {
        let mut provider = json!({"instanceId": "codex", "driver": "codex", "enabled": true,
            "version": "1.0.0", "versionAdvisory": {"status": "behind_latest",
            "latestVersion": "1.1.0", "canUpdate": true}});
        for (key, value) in more.as_object().unwrap() {
            provider[key] = value.clone();
        }
        provider
    };
    let updates = provider_updates(&json!([
        provider(json!({})),
        provider(json!({"driver": "claudeAgent", "installedVersion": "2.0.0",
            "versionAdvisory": {"status": "current"},
            "updateState": {"status": "succeeded", "finishedAt": "2026-12-01T00:00:00.000Z",
                "message": null}})),
    ]));
    let shown: Vec<_> = updates
        .iter()
        .map(|update| {
            (
                &*update.name,
                update.version.as_deref(),
                update.can_update,
                update.state,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Codex", Some("1.0.0"), true, UpdateState::Idle),
            ("Claude Code", Some("2.0.0"), false, UpdateState::Succeeded),
        ]
    );
    assert!(updates[1].finished_ms.is_some());
    for excluded in [
        json!({"enabled": false}),
        json!({"compatibilityAdvisory": {"latestVersionStatus": "broken"}}),
        json!({"compatibilityAdvisory": {"latestVersionStatus": "unsupported"}}),
        json!({"versionAdvisory": {"status": "current"}}),
    ] {
        let offered = provider_updates(&json!([provider(excluded.clone())]));
        assert!(offered.is_empty(), "{excluded}");
    }
}
