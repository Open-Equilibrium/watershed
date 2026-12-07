use serde_json::json;

use crate::t3::Projection;
use crate::thread::repositories::{Scope, changed};

#[test]
fn a_thread_lists_the_repositories_it_changed_most_recent_first_but_not_its_own_folder() {
    let projection = Projection {
        scopes: vec![
            json!({"id": "root", "cwd": "/p"}),
            json!({"id": "api", "cwd": "/p/api", "repositoryPath": "/p/api", "label": "api"}),
            json!({"id": "web", "cwd": "/p/web", "repositoryPath": "/p/web"}),
            json!({"id": "own", "cwd": "/p/own", "repositoryPath": "/p/own", "label": "own"}),
        ],
        checkpoints: vec![
            json!({"scopeId": "api", "runId": "r1", "ordinalWithinScope": 1}),
            json!({"scopeId": "api", "runId": null, "ordinalWithinScope": 9}),
            json!({"scopeId": "web", "runId": "r1", "ordinalWithinScope": 2}),
        ],
        ..Projection::default()
    };
    assert_eq!(
        changed(&projection, "/p/own"),
        vec![
            Scope {
                name: "web".to_owned(),
                repository_path: "/p/web".to_owned(),
                cwd: "/p/web".to_owned(),
            },
            Scope {
                name: "api".to_owned(),
                repository_path: "/p/api".to_owned(),
                cwd: "/p/api".to_owned(),
            },
        ]
    );
}
