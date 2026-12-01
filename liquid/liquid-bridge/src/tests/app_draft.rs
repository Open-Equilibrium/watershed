use std::sync::{Arc, Mutex};

use super::app_view::TODO_UI;
use super::app_view::todo_fixture;
use super::workspace::{mutation, query_on, resource};
use crate::api::workspace::{
    BridgeApp, BridgeAppChangeKind, BridgeMutation, BridgeMutationKind, BridgeQueryKind,
    BridgeResource, BridgeResourceKind,
};
use liquid_core::{BlockId, Mutation, PageId};

fn summary(workspace: &crate::api::replica::LiquidWorkspace, page: &str, app: &str) -> BridgeApp {
    workspace
        .query(query_on(page, app, BridgeQueryKind::App))
        .unwrap()
        .app
        .unwrap()
}

#[test]
fn a_draft_and_its_versions_round_trip_through_the_bridge() {
    let (_folder, workspace, page, app) = todo_fixture("app-draft-bridge");
    let on = |kind| BridgeMutation {
        page: Some(page.clone()),
        block: Some(app.clone()),
        ..mutation(kind)
    };
    let ui = TODO_UI.replace("Add</Button>", "Save</Button>");

    workspace
        .apply(BridgeMutation {
            path: Some("ui.tsx".into()),
            text: Some(ui),
            ..on(BridgeMutationKind::SetAppDraftFile)
        })
        .unwrap();
    let draft = summary(&workspace, &page, &app).draft.unwrap();
    assert_eq!(draft.check, None);
    assert_eq!(draft.changes.len(), 1);
    assert_eq!(draft.changes[0].path, "ui.tsx");
    assert_eq!(draft.changes[0].kind, BridgeAppChangeKind::Changed);
    assert!(
        draft.changes[0]
            .patch
            .lines()
            .any(|line| line.starts_with("+") && line.contains("Save"))
    );

    workspace
        .apply(BridgeMutation {
            text: Some("Checked by the test".into()),
            ..on(BridgeMutationKind::SetAppDraftCheck)
        })
        .unwrap();
    assert_eq!(
        summary(&workspace, &page, &app)
            .draft
            .unwrap()
            .check
            .as_deref(),
        Some("Checked by the test")
    );

    workspace
        .apply(BridgeMutation {
            text: Some("Saves instead of adds".into()),
            ..on(BridgeMutationKind::SetAppDraftSummary)
        })
        .unwrap();
    workspace
        .apply(BridgeMutation {
            version: 2,
            ..on(BridgeMutationKind::ApplyAppDraft)
        })
        .unwrap();
    let applied = summary(&workspace, &page, &app);
    assert!(applied.draft.is_none());
    assert_eq!(
        applied
            .versions
            .iter()
            .map(|version| (version.number, version.in_use, version.summary.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, false, "First version"),
            (2, true, "Saves instead of adds")
        ]
    );
    assert!(!applied.versions[1].author.is_empty());
    assert!(!applied.versions[1].action.is_empty());

    workspace
        .apply(BridgeMutation {
            version: 1,
            ..on(BridgeMutationKind::RestoreAppVersion)
        })
        .unwrap();
    assert_eq!(
        summary(&workspace, &page, &app)
            .versions
            .iter()
            .map(|version| (version.number, version.in_use))
            .collect::<Vec<_>>(),
        [(1, true), (2, false)]
    );

    workspace
        .apply(BridgeMutation {
            path: Some("notes.ts".into()),
            text: Some("export const notes = 1;".into()),
            ..on(BridgeMutationKind::SetAppDraftFile)
        })
        .unwrap();
    workspace
        .apply(on(BridgeMutationKind::DiscardAppDraft))
        .unwrap();
    assert!(summary(&workspace, &page, &app).draft.is_none());
}

#[test]
fn a_draft_written_through_the_core_reaches_the_app_block_subscribers() {
    let (_folder, workspace, page, app) = todo_fixture("app-draft-live");
    let seen: Arc<Mutex<Vec<i64>>> = Arc::default();
    let sink = seen.clone();
    workspace
        .watch(
            1,
            BridgeResource {
                page: Some(page.clone()),
                block: Some(app.clone()),
                ..resource(BridgeResourceKind::Block)
            },
            move |change| {
                sink.lock().unwrap().push(change.seq);
                true
            },
        )
        .unwrap();
    let before = seen.lock().unwrap().len();

    workspace
        .apply_core(Mutation::SetAppDraftFile {
            page: PageId::parse(&page).unwrap(),
            block: BlockId::parse(&app).unwrap(),
            path: "ui.tsx".into(),
            text: TODO_UI.replace("Add</Button>", "Save</Button>"),
        })
        .unwrap();

    let after = seen.lock().unwrap().clone();
    assert!(after.len() > before, "{after:?}");
    assert!(after.last().is_some_and(|seq| *seq > 0), "{after:?}");
}
