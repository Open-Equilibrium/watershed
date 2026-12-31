use serde_json::Value;

use crate::t3::answer::{Answer, answers, later, optional};

const DIFF_PAGE_LIMIT: usize = 20;

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestFile of "/api/pull-requests/diff.omittedFileStats.[]" {
        pub path: String,
        pub added: u32 = "additions",
        pub removed: u32 = "deletions",
        pub patch: String => later,
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestDiff {
    pub files: Vec<PullRequestFile>,
    pub more: bool,
}

pub(crate) async fn read_diff<F, Fut>(mut fetch: F) -> Result<PullRequestDiff, String>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<Value, String>>,
{
    let mut patch = String::new();
    let mut omitted = Vec::new();
    let mut cursor = None;
    for _ in 0..DIFF_PAGE_LIMIT {
        let page = fetch(cursor.take()).await?;
        patch.push_str(page["patch"].as_str().unwrap_or_default());
        omitted.extend(Vec::<PullRequestFile>::of(&page["omittedFileStats"]));
        cursor = optional(&page["nextCursor"]);
        if cursor.is_none() {
            break;
        }
    }
    let mut files = files_of(&patch);
    files.extend(omitted);
    Ok(PullRequestDiff {
        files,
        more: cursor.is_some(),
    })
}

pub(crate) fn files_of(patch: &str) -> Vec<PullRequestFile> {
    let mut files: Vec<PullRequestFile> = Vec::new();
    for (file, patch) in crate::diff::split(patch) {
        match files.last_mut().filter(|last| last.path == file.path) {
            Some(last) => {
                last.added += file.added;
                last.removed += file.removed;
                last.patch.push_str(&patch);
            }
            None => files.push(PullRequestFile {
                path: file.path,
                added: file.added,
                removed: file.removed,
                patch,
            }),
        }
    }
    files
}
