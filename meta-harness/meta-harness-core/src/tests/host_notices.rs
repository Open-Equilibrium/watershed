use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk};
use super::within;
use crate::host::notices::{
    ForceStop, ForceStopEnd, HostNotices, PressureKind::*, after, force_stop_of, notices,
};
use crate::host::provider_update::{UpdateState, provider_updates};

fn sample(levels: Value) -> Value {
    let mut sample = json!({"memory": "none", "cpu": "none", "io": "none", "disk": "none",
        "diskFreeBytes": null, "heaviestAgents": []});
    for (key, value) in levels.as_object().unwrap() {
        sample[key] = value.clone();
    }
    sample
}

fn warned(levels: Value) -> Vec<(crate::PressureKind, Option<u64>)> {
    let event = json!({"type": "hostPressureUpdated", "payload": sample(levels)});
    after(&HostNotices::default(), &event)
        .and_then(|notices| notices.pressure)
        .into_iter()
        .flat_map(|pressure| pressure.warnings)
        .map(|warning| (warning.kind, warning.since_ms))
        .collect()
}

#[test]
fn only_a_stalling_host_warns_and_the_most_actionable_cause_comes_first() {
    assert_eq!(
        warned(json!({"io": "severe", "cpu": "elevated", "disk": "severe",
            "severeSince": {"io": 5}})),
        [(Disk, None), (Io, Some(5))]
    );
    assert!(warned(json!({"memory": "elevated", "io": "elevated"})).is_empty());
    assert!(warned(json!({"memory": "severe", "macOSMemory": null})).is_empty());
    assert_eq!(
        warned(json!({"memory": "elevated", "macOSMemory": {"since": 7, "agentBytes": null}})),
        [(Memory, Some(7))]
    );
}

#[test]
fn a_forced_stop_says_how_the_agent_ended_and_who_keeps_its_process() {
    let ended = |outcome: &str, shared: Value| {
        force_stop_of(&json!({"outcome": outcome, "sharedWithThreadIds": shared}))
    };
    let stop = |end, shared_with| Ok(ForceStop { end, shared_with });
    assert_eq!(ended("killed", json!([])), stop(ForceStopEnd::Stopped, 0));
    assert_eq!(ended("released", json!([])), stop(ForceStopEnd::Stopped, 0));
    assert_eq!(
        ended("releasing", json!([])),
        stop(ForceStopEnd::ShuttingDown, 0)
    );
    assert_eq!(
        ended("shared", json!(["t2", "t3"])),
        stop(ForceStopEnd::Shared, 2)
    );
    assert!(ended("unknown", json!([])).is_err());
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

#[tokio::test(flavor = "multi_thread")]
async fn a_host_asks_for_its_pressure_and_a_new_snapshot_drops_the_old_sample() {
    const CONFIG: &str = "subscribeServerConfig";
    let snapshot = || json!({"type": "snapshot", "config": {"providers": []}});
    let fake = Fake::start(move |_, _, id| vec![chunk(id, vec![snapshot()])]).await;
    let mut notices = notices(&fake.client().await).await.unwrap();
    assert_eq!(notices.current(), HostNotices::default());
    assert_eq!(fake.payloads(CONFIG), [json!({"hostPressure": true})]);
    let severe = sample(json!({"io": "severe", "heaviestAgents": [
        {"threadId": "t1", "agent": "codex", "memoryBytes": 9, "cpuCores": 1.5}]}));
    fake.push(
        CONFIG,
        vec![json!({"type": "hostPressureUpdated", "payload": severe})],
    );
    let pressure = within("the warning", notices.changed())
        .await
        .unwrap()
        .pressure;
    let agents = pressure.unwrap().agents;
    assert_eq!((&*agents[0].agent, agents[0].memory_bytes), ("codex", 9));
    fake.push(CONFIG, vec![snapshot()]);
    let after = within("the new snapshot", notices.changed()).await.unwrap();
    assert_eq!(after, HostNotices::default());
}
