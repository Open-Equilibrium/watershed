use std::path::Path;

use serde_json::Value;

use super::answer::each;

pub(crate) fn projects_of(shell: &Value) -> impl Iterator<Item = &Value> {
    each(&shell["snapshot"]["projects"])
}

pub(crate) fn live_projects(shell: &Value) -> impl Iterator<Item = &Value> {
    projects_of(shell).filter(|project| project["deletedAt"].is_null())
}

pub(crate) fn project_at<'a>(shell: &'a Value, root: &str) -> Option<&'a Value> {
    live_projects(shell).find(|project| project["workspaceRoot"] == root)
}

pub(crate) fn project_at_path<'a>(shell: &'a Value, root: &str) -> Option<&'a Value> {
    live_projects(shell).find(|project| {
        let found = project["workspaceRoot"].as_str();
        found.is_some_and(|found| Path::new(found) == Path::new(root))
    })
}

pub(crate) fn project_of_thread<'a>(shell: &'a Value, thread: &str) -> Option<&'a Value> {
    let id = thread_project_id(shell, thread)?;
    projects_of(shell).find(|project| project["id"] == id)
}

pub(crate) fn thread_project_id<'a>(shell: &'a Value, thread: &str) -> Option<&'a str> {
    let thread = each(&shell["snapshot"]["threads"]).find(|listed| listed["id"] == thread)?;
    thread["projectId"].as_str()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{project_at, project_at_path};

    #[test]
    fn a_move_targets_the_exact_root_even_when_an_alias_comes_first() {
        let shell = json!({"snapshot":{"projects":[
            {"id":"alias","workspaceRoot":"/work/./demo"},
            {"id":"target","workspaceRoot":"/work/demo"}
        ]}});
        assert_eq!(project_at(&shell, "/work/demo").unwrap()["id"], "target");
        assert!(project_at(&shell, "/work/demo/").is_none());
    }

    #[test]
    fn a_project_is_found_by_every_spelling_of_its_folder_until_it_is_deleted() {
        let listed = |deleted: Option<&str>| {
            json!({"snapshot": {"projects": [
            {"workspaceRoot": "/work/demo", "deletedAt": deleted}, {}]}})
        };
        let shell = listed(None);
        let found = [
            "/work/demo",
            "/work/demo/",
            "/work/./demo",
            "/work/demo2",
            "",
        ]
        .map(|root| project_at_path(&shell, root).is_some());
        assert_eq!(found, [true, true, true, false, false]);
        assert!(project_at_path(&listed(Some("2026-12-06")), "/work/demo").is_none());
    }
}
