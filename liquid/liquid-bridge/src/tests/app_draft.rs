use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::app_view::TODO_UI;
use super::app_view::todo_fixture;
use super::workspace::{Folder, mutation, open, query_on, resource};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{
    BridgeApp, BridgeAppChangeKind, BridgeDraftConnection, BridgeMutation, BridgeMutationKind,
    BridgeQueryKind, BridgeResource, BridgeResourceKind,
};
use liquid_core::{BlockId, Mutation, PageId};

const CONNECTED_APP: &str = r#"import { app, connection, query } from "liquid:app";

export default app({
  connections: { workouts: connection() },
  queries: {
    count: query((db) => db.table("workouts").list().length),
  },
});
"#;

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
    assert_eq!(draft.thread, None);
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
    assert!(applied.versions[1].author.is_some());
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
                block: Some(app.clone()),
                ..resource(BridgeResourceKind::App)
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

fn connected_app(name: &str) -> (Folder, LiquidWorkspace, String, String, String) {
    let (folder, workspace) = open(name);
    workspace
        .with_core(|core| core.set_app_runtime(super::role::test_app_runtime()))
        .unwrap();
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Private".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let page = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Fitness".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let table = workspace
        .apply(BridgeMutation {
            area: Some(area),
            text: Some("Workouts".into()),
            ..mutation(BridgeMutationKind::CreateTable)
        })
        .unwrap()
        .block
        .unwrap();
    let app = workspace
        .apply_core(Mutation::CreateApp {
            page: PageId::parse(&page).unwrap(),
            after: None,
            name: "Habits".into(),
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".to_owned(), CONNECTED_APP.to_owned())]),
        })
        .unwrap()
        .block
        .unwrap();
    (folder, workspace, page, app, table)
}

fn draft_connection(alias: &str, table: Option<&str>) -> BridgeDraftConnection {
    BridgeDraftConnection {
        alias: alias.into(),
        table: table.map(str::to_owned),
    }
}

#[test]
fn a_draft_connection_reaches_the_bridge_as_the_table_it_binds_or_drops() {
    let (_folder, workspace, page, app, table) = connected_app("app-draft-connection-bridge");
    let on = |kind| BridgeMutation {
        page: Some(page.clone()),
        block: Some(app.clone()),
        ..mutation(kind)
    };

    workspace
        .apply(BridgeMutation {
            text: Some("workouts".into()),
            table: Some(table.clone()),
            ..on(BridgeMutationKind::BindAppConnection)
        })
        .unwrap();
    workspace
        .apply(BridgeMutation {
            text: Some("workouts".into()),
            ..on(BridgeMutationKind::RemoveAppDraftConnection)
        })
        .unwrap();
    assert_eq!(
        summary(&workspace, &page, &app).draft.unwrap().connections,
        [draft_connection("workouts", None)]
    );

    workspace
        .apply(BridgeMutation {
            text: Some("workouts".into()),
            table: Some(table.clone()),
            ..on(BridgeMutationKind::SetAppDraftConnection)
        })
        .unwrap();
    assert_eq!(
        summary(&workspace, &page, &app).draft.unwrap().connections,
        []
    );
}

#[test]
fn a_draft_connection_to_a_deleted_table_is_labelled_by_the_table() {
    let (_folder, workspace, page, app, table) = connected_app("app-draft-connection-deleted");
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: Some(app.clone()),
            text: Some("workouts".into()),
            table: Some(table.clone()),
            ..mutation(BridgeMutationKind::SetAppDraftConnection)
        })
        .unwrap();
    assert_eq!(
        summary(&workspace, &page, &app).draft.unwrap().connections,
        [draft_connection("workouts", Some("Workouts"))]
    );
    workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            ..mutation(BridgeMutationKind::DeleteTable)
        })
        .unwrap();

    assert_eq!(
        summary(&workspace, &page, &app).draft.unwrap().connections,
        [draft_connection("workouts", Some(&table))]
    );
}
