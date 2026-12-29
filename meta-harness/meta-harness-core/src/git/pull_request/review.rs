use crate::shown::{ShownLines, ShownName, ShownText};
use serde_json::{Value, json};

use crate::git::Git;
use crate::git::reaction::{Reaction, reactions_of};
use crate::git::read::{list, optional, optional_count, shown, text, with};
use crate::git::review_guide::ReviewGuideState;
use crate::host::each;

const VIEWED_BATCH: usize = 500;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FileViewed {
    pub path: String,
    pub state: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadComment {
    pub id: String,
    pub author: Option<ShownName>,
    pub body: ShownLines,
    pub at: String,
    pub can_edit: bool,
    pub reactions: Vec<Reaction>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ReviewThread {
    pub id: String,
    pub path: String,
    pub line: Option<u32>,
    pub side: String,
    pub resolved: bool,
    pub outdated: bool,
    pub comments: Vec<ThreadComment>,
    pub comment_count: u32,
    pub more: Option<String>,
    pub can_resolve: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum ReviewPosition {
    Added {
        new_line: u32,
    },
    Deleted {
        old_line: u32,
    },
    Context {
        old_line: u32,
        new_line: u32,
        side: String,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LineComment {
    pub path: String,
    pub position: ReviewPosition,
    pub start: Option<ReviewPosition>,
    pub body: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TimelineEvent {
    pub oid: Option<String>,
    pub at: String,
    pub kind: String,
    pub author: Option<ShownName>,
    pub text: ShownText,
    pub state: Option<String>,
    pub id: Option<String>,
    pub reactions: Vec<Reaction>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestActivity {
    pub events: Vec<TimelineEvent>,
    pub reactions: Vec<Reaction>,
    pub truncated: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewVerdict {
    Comment,
    Approve,
    RequestChanges,
}

impl ReviewPosition {
    fn to_t3(&self) -> Value {
        match self {
            Self::Added { new_line } => json!({"kind": "added", "newLine": new_line}),
            Self::Deleted { old_line } => json!({"kind": "deleted", "oldLine": old_line}),
            Self::Context {
                old_line,
                new_line,
                side,
            } => json!({"kind": "context", "oldLine": old_line, "newLine": new_line,
                "side": side}),
        }
    }
}

impl LineComment {
    fn to_t3(&self) -> Value {
        let start = self.start.as_ref().map(ReviewPosition::to_t3);
        with(
            json!({"path": self.path, "position": self.position.to_t3(), "body": self.body}),
            json!({"startPosition": start}),
        )
    }
}

impl ThreadComment {
    fn of(comment: &Value) -> Self {
        Self {
            id: text(&comment["id"]),
            author: optional(&comment["author"]["login"]),
            body: shown(&comment["body"]),
            at: text(&comment["createdAt"]),
            can_edit: comment["canEdit"] == true,
            reactions: reactions_of(&comment["reactions"]),
        }
    }
}

impl ReviewThread {
    fn of(thread: &Value) -> Self {
        let comments = list(&thread["comments"], ThreadComment::of);
        let read = u32::try_from(comments.len()).unwrap_or(u32::MAX);
        Self {
            id: text(&thread["id"]),
            path: text(&thread["path"]),
            line: thread["line"].as_u64().and_then(|n| n.try_into().ok()),
            side: text(&thread["side"]),
            resolved: thread["isResolved"] == true,
            outdated: thread["isOutdated"] == true,
            comment_count: optional_count(&thread["commentCount"]).unwrap_or(read),
            comments,
            more: optional(&thread["nextCommentsCursor"]),
            can_resolve: thread["canResolve"] != false,
        }
    }
}

pub(crate) fn timeline_of(activity: &Value) -> Vec<TimelineEvent> {
    let commits = each(&activity["commits"]).map(|commit| TimelineEvent {
        oid: optional(&commit["oid"]),
        at: text(&commit["committedDate"]),
        kind: "commit".to_owned(),
        author: optional(&commit["authors"][0]["login"]),
        text: shown(&commit["messageHeadline"]),
        state: None,
        id: None,
        reactions: Vec::new(),
    });
    let comments = each(&activity["comments"]).map(|comment| TimelineEvent {
        oid: None,
        at: text(&comment["createdAt"]),
        kind: match comment["kind"].as_str() {
            Some("review") => "review".to_owned(),
            _ => "comment".to_owned(),
        },
        author: optional(&comment["author"]["login"]),
        text: shown(&comment["body"]),
        state: optional(&comment["reviewState"]),
        id: optional(&comment["id"]),
        reactions: reactions_of(&comment["reactions"]),
    });
    let mut events: Vec<TimelineEvent> = commits.chain(comments).collect();
    events.sort_by(|a, b| a.at.cmp(&b.at));
    events
}

impl Git {
    pub async fn pull_request_activity(&self, number: u64) -> Result<PullRequestActivity, String> {
        let activity = self.on_pull_request(number, "activity", json!({})).await?;
        Ok(PullRequestActivity {
            events: timeline_of(&activity),
            reactions: reactions_of(&activity["reactions"]),
            truncated: activity["commentsTruncated"] == true,
        })
    }

    pub async fn pull_request_threads(&self, number: u64) -> Result<Vec<ReviewThread>, String> {
        let activity = self.on_pull_request(number, "activity", json!({})).await?;
        Ok(list(&activity["reviewThreads"], ReviewThread::of))
    }

    pub async fn pull_request_thread_comments(
        &self,
        number: u64,
        thread: &str,
        cursor: &str,
    ) -> Result<(Vec<ThreadComment>, Option<String>), String> {
        let fields = json!({"threadId": thread, "cursor": cursor});
        let page = self
            .on_pull_request(number, "threadComments", fields)
            .await?;
        let comments = list(&page["comments"], ThreadComment::of);
        Ok((comments, optional(&page["nextCursor"])))
    }

    pub async fn reply_to_thread(
        &self,
        number: u64,
        thread: &str,
        body: &str,
    ) -> Result<(), String> {
        let fields = json!({"threadId": thread, "body": body});
        self.act_on_pull_request(number, "replyToThread", fields)
            .await
    }

    pub async fn resolve_thread(
        &self,
        number: u64,
        thread: &str,
        resolved: bool,
    ) -> Result<(), String> {
        let fields = json!({"threadId": thread, "resolved": resolved});
        self.act_on_pull_request(number, "setThreadResolution", fields)
            .await
    }

    pub async fn pull_request_viewed(&self, number: u64) -> Result<Vec<FileViewed>, String> {
        let result = self
            .on_pull_request(number, "filesViewed", json!({}))
            .await?;
        Ok(each(&result["files"])
            .filter(|file| file["state"] != "unviewed")
            .map(|file| FileViewed {
                path: text(&file["path"]),
                state: text(&file["state"]),
            })
            .collect())
    }

    pub async fn set_pull_request_viewed(
        &self,
        number: u64,
        files: &[(String, bool)],
    ) -> Result<(), String> {
        let reference = self.pull_request_to_change(number).await?;
        for batch in files.chunks(VIEWED_BATCH) {
            let marks: Value = batch
                .iter()
                .map(|(path, viewed)| json!({"path": path, "viewed": viewed}))
                .collect();
            let payload = with(reference.clone(), json!({"files": marks}));
            let tag = "pullRequests.setFilesViewed";
            self.client.call(tag, payload).await?;
        }
        Ok(())
    }

    pub async fn submit_review(
        &self,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
        comments: &[LineComment],
        expected_head_sha: Option<&str>,
    ) -> Result<(), String> {
        let comments: Value = comments.iter().map(LineComment::to_t3).collect();
        let fields = json!({"verdict": verdict, "body": body, "comments": comments,
            "expectedHeadSha": expected_head_sha});
        self.act_on_pull_request(number, "submitReview", fields)
            .await
    }

    pub async fn comment_on_pull_request(&self, number: u64, body: &str) -> Result<(), String> {
        self.act_on_pull_request(number, "comment", json!({"body": body}))
            .await
    }

    pub async fn update_comment(
        &self,
        number: u64,
        comment: &str,
        body: &str,
    ) -> Result<(), String> {
        let fields = json!({"commentId": comment, "kind": "review-comment", "body": body});
        self.act_on_pull_request(number, "updateComment", fields)
            .await
    }

    pub async fn review_guide(&self, number: u64) -> Result<ReviewGuideState, String> {
        let state = self
            .on_pull_request(number, "reviewGuide", json!({}))
            .await?;
        serde_json::from_value(state)
            .map_err(|error| format!("T3 sent a review guide Meta-Harness cannot read: {error}"))
    }

    pub async fn generate_review_guide(&self, number: u64) -> Result<(), String> {
        self.act_on_pull_request(number, "generateReviewGuide", json!({}))
            .await
    }
}
