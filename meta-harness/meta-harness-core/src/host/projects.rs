use crate::host::each;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::{Host, Project, text};
use crate::store::now_ms;
use crate::t3::{Client, RESOLVED, fresh_id, iso};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HostProject {
    pub root: String,
    pub title: String,
    pub remote_url: Option<String>,
}

#[derive(Clone, Copy)]
enum Remote<'a> {
    OfEach,
    Of(&'a str),
    Cloned(&'a str),
}

impl Remote<'_> {
    fn is_awaited(self, root: &str, resolved: bool) -> bool {
        match self {
            Self::OfEach => !resolved,
            Self::Of(wanted) => !resolved && wanted == root,
            Self::Cloned(wanted) => wanted == root,
        }
    }
}

const REMOTE_WAIT: Duration = Duration::from_secs(2);
const CLONE_WAIT: Duration = Duration::from_secs(30 * 60);
const POLL: Duration = Duration::from_millis(100);

impl Host {
    pub async fn projects(&self) -> Result<Vec<HostProject>, String> {
        projects(&self.client, Remote::OfEach).await
    }

    pub async fn git_projects(&self) -> Result<Vec<HostProject>, String> {
        git_projects(&self.client).await
    }

    pub async fn add_project(&self, root: &str) -> Result<HostProject, String> {
        self.project(Path::new(root)).await?;
        listed(&self.client, Remote::Of(root), root)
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
        listed(&self.client, Remote::Cloned(&root), &root)
            .await?
            .ok_or_else(|| format!("T3 has no project at {root} after the clone."))
    }
}

impl Project {
    pub(crate) async fn is_listed(&self, thread: &str) -> Result<bool, String> {
        Ok(self.threads().await?.iter().any(|known| known.id == thread))
    }
}

async fn projects(client: &Client, remote: Remote<'_>) -> Result<Vec<HostProject>, String> {
    let deadline = Instant::now() + REMOTE_WAIT;
    loop {
        let shell = super::shell_snapshot(client).await?;
        let projects = projects_of(&shell);
        let resolved: HashSet<&str> = each(&shell["snapshot"][RESOLVED])
            .filter_map(Value::as_str)
            .collect();
        let awaited = projects.iter().any(|project| {
            let root = project.root.as_str();
            project.remote_url.is_none() && remote.is_awaited(root, resolved.contains(root))
        });
        if !awaited || Instant::now() >= deadline {
            return Ok(projects);
        }
        tokio::time::sleep(POLL).await;
    }
}

pub(crate) async fn git_projects(client: &Client) -> Result<Vec<HostProject>, String> {
    let mut projects = projects_of(&*super::shell_snapshot(client).await?);
    projects.retain(|project| project.remote_url.is_some());
    Ok(projects)
}

async fn listed(
    client: &Client,
    remote: Remote<'_>,
    root: &str,
) -> Result<Option<HostProject>, String> {
    Ok(projects(client, remote)
        .await?
        .into_iter()
        .find(|project| project.root == root))
}

fn projects_of(shell: &Value) -> Vec<HostProject> {
    each(&shell["snapshot"]["projects"])
        .filter(|project| project["deletedAt"].is_null())
        .map(|project| HostProject {
            root: text(&project["workspaceRoot"]),
            title: text(&project["title"]),
            remote_url: project["repositoryIdentity"]["locator"]["remoteUrl"]
                .as_str()
                .map(str::to_owned),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::t3::SHELL;
    use crate::tests::fake_t3::{Fake, chunk};
    use crate::tests::within;

    const PLAIN: &str = "/plain";

    fn project(remote: Option<&str>) -> Value {
        let identity = remote.map(|url| json!({"locator": {"remoteUrl": url}}));
        json!({"id": "p", "title": "plain", "workspaceRoot": PLAIN, "repositoryIdentity": identity})
    }

    fn looked_up(remote: Option<&str>) -> Value {
        json!({"kind": "snapshot", RESOLVED: [PLAIN],
            "snapshot": {"projects": [project(remote)], "threads": []}})
    }

    async fn started(news: Vec<Value>) -> (Fake, Client) {
        let whole = json!({"kind": "snapshot",
            "snapshot": {"projects": [project(None)], "threads": []}});
        let fake = Fake::start(move |tag, _, id| {
            let told = [vec![whole.clone()], news.clone()].concat();
            let shell = (tag == SHELL).then(|| chunk(id, told));
            shell.into_iter().collect()
        })
        .await;
        let client = fake.client().await;
        client.shell().await.unwrap();
        (fake, client)
    }

    #[tokio::test]
    async fn a_project_that_t3_found_no_remote_for_is_listed_at_once() {
        let (_fake, client) = started(vec![looked_up(None)]).await;
        within("the look at the project", async {
            while client.shell().await.unwrap()["snapshot"][RESOLVED].is_null() {
                tokio::task::yield_now().await;
            }
        })
        .await;
        tokio::time::pause();
        for remote in [Remote::OfEach, Remote::Of(PLAIN)] {
            let asked = Instant::now();
            let listed = projects(&client, remote).await.unwrap();
            assert_eq!(listed[0].root, PLAIN);
            assert!(asked.elapsed().is_zero(), "{:?}", asked.elapsed());
        }
    }

    #[tokio::test]
    async fn a_remote_that_t3_still_looks_up_is_waited_for() {
        let url = "https://example.com/repo.git";
        let before = vec![looked_up(None)];
        for (remote, before) in [
            (Remote::OfEach, vec![]),
            (Remote::Of(PLAIN), vec![]),
            (Remote::Cloned(PLAIN), before),
        ] {
            let (fake, client) = started(before).await;
            let mut listing = std::pin::pin!(projects(&client, remote));
            tokio::select! {
                biased;
                _ = &mut listing => panic!("the remote is not known yet"),
                () = tokio::time::sleep(POLL * 2) => {}
            }
            fake.push(SHELL, vec![looked_up(Some(url))]);
            let listed = within("the project", listing).await.unwrap();
            assert_eq!(listed[0].remote_url.as_deref(), Some(url));
        }
    }
}
