#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewGuideState {
    pub guide: Option<ReviewGuide>,
    pub run: Option<GuideRun>,
    pub current_head_sha: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewGuide {
    pub head_sha: String,
    pub generated_at: String,
    pub stops: Vec<GuideStop>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GuideStop {
    pub title: String,
    pub summary: String,
    pub attention: Option<GuideAttention>,
    #[serde(default)]
    pub excerpts: Vec<GuideExcerpt>,
    #[serde(default)]
    pub files: Vec<GuideFile>,
    #[serde(default)]
    pub notes: Vec<GuideNote>,
    #[serde(default)]
    pub questions: Vec<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GuideAttention {
    pub kind: String,
    pub note: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GuideExcerpt {
    pub path: String,
    pub side: String,
    pub start: u32,
    pub end: u32,
    pub caption: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GuideFile {
    pub path: String,
    pub note: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GuideNote {
    pub path: String,
    pub line: u32,
    pub title: String,
    pub body: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "_tag", rename_all_fields = "camelCase")]
pub enum GuideRun {
    Running {
        head_sha: String,
        started_at: String,
    },
    Failed {
        head_sha: String,
        failed_at: String,
        #[serde(default)]
        detail: Option<String>,
    },
}
