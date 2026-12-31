use crate::shown::{ShownLines, ShownName, ShownText};
use serde_json::{Value, json};

use crate::git::Git;
use crate::git::reaction::{Reaction, reactions_of};
use crate::git::read::with;
use crate::git::review_guide::ReviewGuideState;
use crate::t3::answer::{Answer, answers, each, optional, shown, text, unless_refused};

const VIEWED_BATCH: usize = 500;

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct FileViewed of "pullRequests.filesViewed.files.[]" {
        pub path: String,
        pub state: String,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct ThreadComment {
        pub id: String,
        pub author: Option<ShownName> = "author.login",
        pub body: ShownLines,
        pub at: String = "createdAt",
        pub can_edit: bool = "canEdit",
        pub reactions: Vec<Reaction> = "reactions" => reactions_of,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct ReviewThread {
        pub id: String,
        pub path: String,
        pub line: Option<u32> = "line" => |line| line.as_u64().and_then(|line| line.try_into().ok()),
        pub side: String,
        pub resolved: bool = "isResolved",
        pub outdated: bool = "isOutdated",
        pub comments: Vec<ThreadComment>,
        pub comment_count: u32 => comment_count,
        pub more: Option<String> = "nextCommentsCursor",
        pub can_resolve: bool = "canResolve" => unless_refused,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
    pub struct PullRequestActivity {
        pub events: Vec<TimelineEvent> => timeline_of,
        pub reactions: Vec<Reaction> = "reactions" => reactions_of,
        pub truncated: bool = "commentsTruncated",
    }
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

fn comment_count(thread: &Value) -> u32 {
    let read = u32::try_from(each(&thread["comments"]).count()).unwrap_or(u32::MAX);
    Answer::read(&thread["commentCount"]).unwrap_or(read)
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
    pub async fn pull_request_viewed(&self, number: u64) -> Result<Vec<FileViewed>, String> {
        let tag = "pullRequests.filesViewed";
        let read = self.on_pull_request(number, tag, json!({})).await?;
        let mut files: Vec<FileViewed> = Answer::of(&read["files"]);
        files.retain(|file| file.state != "unviewed");
        Ok(files)
    }

    pub async fn set_pull_request_viewed(
        &self,
        number: u64,
        files: &[(String, bool)],
    ) -> Result<(), String> {
        let reference = self.pull_request_reference(number).await?;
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
        let tag = "pullRequests.submitReview";
        self.on_pull_request(number, tag, fields).await.map(drop)
    }

    pub async fn review_guide(&self, number: u64) -> Result<ReviewGuideState, String> {
        let tag = "pullRequests.reviewGuide";
        let state = self.on_pull_request(number, tag, json!({})).await?;
        serde_json::from_value(state)
            .map_err(|error| format!("T3 sent a review guide Meta-Harness cannot read: {error}"))
    }
}
