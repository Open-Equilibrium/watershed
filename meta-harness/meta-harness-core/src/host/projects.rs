use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Host, Project, text};
use crate::store::now_ms;
use crate::t3::{Client, fresh_id, iso};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HostProject {
    pub root: String,
    pub title: String,
    pub remote_url: Option<String>,
}

const REMOTE_WAIT: Duration = Duration::from_secs(2);
const CLONE_WAIT: Duration = Duration::from_secs(30 * 60);
const POLL: Duration = Duration::from_millis(100);

impl Host {
    pub async fn projects(&self) -> Result<Vec<HostProject>, String> {
        projects(&self.client, None).await
    }

    pub async fn git_projects(&self) -> Result<Vec<HostProject>, String> {
        git_projects(&self.client).await
    }

    pub async fn add_project(&self, root: &str) -> Result<HostProject, String> {
        self.project(Path::new(root)).await?;
        listed(&self.client, root)
            .await?
            .ok_or_else(|| format!("T3 has no project at {root} after it was added."))
    }

    pub async fn clone_project(&self, remote_url: &str, path: &str) -> Result<HostProject, String> {
        let id = fresh_id("project");
        let title = Path::new(path).file_name().map_or_else(
            || "project".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let started = self
            .client
            .command(
                "projectClone.start",
                json!({
                    "projectId": id,
                    "title": title,
                    "createdAt": iso(now_ms()),
                    "remoteUrl": remote_url,
                    "destinationPath": path,
                }),
            )
            .await?;
        let root = text(&started["cwd"]);
        await_clone(&self.client, &id).await?;
        listed(&self.client, &root)
            .await?
            .ok_or_else(|| format!("T3 has no project at {root} after the clone."))
    }
}

impl Project {
    pub(crate) async fn is_listed(&self, thread: &str) -> Result<bool, String> {
        Ok(self.threads().await?.iter().any(|known| known.id == thread))
    }
}

pub(crate) async fn projects(
    client: &Client,
    root: Option<&str>,
) -> Result<Vec<HostProject>, String> {
    let deadline = Instant::now() + REMOTE_WAIT;
    loop {
        let projects = read_projects(client).await?;
        let missing = projects
            .iter()
            .any(|project| project.remote_url.is_none() && root.is_none_or(|r| r == project.root));
        if !missing || Instant::now() >= deadline {
            return Ok(projects);
        }
        tokio::time::sleep(POLL).await;
    }
}

pub(crate) async fn git_projects(client: &Client) -> Result<Vec<HostProject>, String> {
    let mut projects = read_projects(client).await?;
    projects.retain(|project| project.remote_url.is_some());
    Ok(projects)
}

async fn listed(client: &Client, root: &str) -> Result<Option<HostProject>, String> {
    Ok(projects(client, Some(root))
        .await?
        .into_iter()
        .find(|project| project.root == root))
}

async fn read_projects(client: &Client) -> Result<Vec<HostProject>, String> {
    let snapshot = client
        .first("orchestration.subscribeShell")
        .await?
        .ok_or("T3 sent no projects")?;
    Ok(snapshot["snapshot"]["projects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|project| project["deletedAt"].is_null())
        .map(|project| HostProject {
            root: text(&project["workspaceRoot"]),
            title: text(&project["title"]),
            remote_url: project["repositoryIdentity"]["locator"]["remoteUrl"]
                .as_str()
                .map(str::to_owned),
        })
        .collect())
}

async fn await_clone(client: &Client, id: &str) -> Result<(), String> {
    let mut clones = client.stream("subscribeProjectClones", json!({})).await?;
    let finished = async {
        while let Some(event) = clones.recv().await {
            let listed: Vec<Value> = event.as_array().cloned().unwrap_or_else(|| vec![event]);
            for clone in listed.iter().filter(|clone| clone["projectId"] == id) {
                match clone["phase"].as_str() {
                    Some("done") => return Ok(()),
                    Some("failed" | "cancelled") => {
                        return Err(format!("The clone failed: {}", text(&clone["error"])));
                    }
                    _ => {}
                }
            }
        }
        Err("T3 stopped reporting the clone.".to_owned())
    };
    tokio::time::timeout(CLONE_WAIT, finished)
        .await
        .unwrap_or_else(|_| Err("The clone did not finish in time.".to_owned()))
}
