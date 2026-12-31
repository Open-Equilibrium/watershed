use std::path::Path;
use std::sync::Arc;

use serde::de::DeserializeOwned;

use super::{Host, Stream};
use crate::api::{self, Call, Checkout, GitCall, ProjectCall, ThreadCall};
use crate::{
    Automation, BranchPullRequests, BrowserViewItem, CommandOutputFrame, GitActionRequest,
    GitProgress, GitStatus, ItemId, LineageChanges, LinkedThreadFrame, LocalServer, Reach,
    RemoteBranches, Resumed, ServerBrowserTab, Snapshot, StartThread, StreamPoint, TerminalEvent,
    ThreadEvent, Watch,
};

fn text_path(path: &Path) -> Result<String, String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        format!(
            "{} is not valid UTF-8, so Meta-Harness cannot send it.",
            path.display()
        )
    })
}

impl Host {
    pub async fn project(&self, root: &Path) -> Result<Project, String> {
        let project = Project {
            host: self.clone(),
            root: text_path(root)?,
        };
        self.call::<()>(project.asks(ProjectCall::Find)).await?;
        Ok(project)
    }

    pub fn git(&self, root: &Path) -> Result<Git, String> {
        Ok(Git::new(self.clone(), Checkout::Project(text_path(root)?)))
    }

    pub fn listed_git(&self, root: String, remote: String) -> Git {
        Git::new(self.clone(), Checkout::Listed { root, remote })
    }
}

fn started_as(requested: Option<&str>, id: String) -> Result<String, String> {
    match requested {
        Some(requested) if requested != id => Err(format!(
            "The host started the thread as {id}, not as {requested}; update Meta-Harness on that host."
        )),
        _ => Ok(id),
    }
}

#[derive(Clone)]
pub struct Project {
    host: Host,
    root: String,
}

impl Project {
    fn asks(&self, call: ProjectCall) -> Call {
        Call::Project {
            root: self.root.clone(),
            call,
        }
    }

    pub(crate) async fn call<T: DeserializeOwned>(&self, call: ProjectCall) -> Result<T, String> {
        self.host.call(self.asks(call)).await
    }

    pub async fn start(&self, start: StartThread) -> Result<Thread, String> {
        let requested = start.thread.clone();
        let id: String = self.call(ProjectCall::Start(start)).await?;
        Ok(self.thread(started_as(requested.as_deref(), id)?))
    }

    pub async fn open(&self, id: &str) -> Result<Thread, String> {
        self.call::<()>(ProjectCall::Open(id.to_owned())).await?;
        Ok(self.thread(id.to_owned()))
    }

    fn thread(&self, id: String) -> Thread {
        Thread {
            host: self.host.clone(),
            root: self.root.clone(),
            id,
        }
    }

    pub fn git(&self) -> Git {
        Git::new(self.host.clone(), Checkout::Project(self.root.clone()))
    }
}

#[derive(Clone)]
pub struct Thread {
    host: Host,
    root: String,
    id: String,
}

macro_rules! streams {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ty => $open:ident $variant:ident { $($fields:tt)* };)*) => {
        $(pub async fn $name(&self, $($arg: $ty),*) -> Result<$out, String> {
            self.host.$open(api::Stream::$variant {
                root: self.root.clone(), id: self.id.clone(), $($fields)*
            }).await
        })*
    };
}

impl Thread {
    pub(crate) async fn call<T: DeserializeOwned>(&self, call: ThreadCall) -> Result<T, String> {
        self.host
            .call(Call::Thread {
                root: self.root.clone(),
                id: self.id.clone(),
                call,
            })
            .await
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn git(&self) -> Git {
        Git::new(
            self.host.clone(),
            Checkout::Thread {
                root: self.root.clone(),
                id: self.id.clone(),
            },
        )
    }

    pub fn repository_git(&self, repository: &str) -> Git {
        Git::new(
            self.host.clone(),
            Checkout::Repository {
                root: self.root.clone(),
                id: self.id.clone(),
                repository: repository.to_owned(),
            },
        )
    }

    streams! {
        subscribe_through(reach: &Reach) -> (Snapshot, Stream<ThreadEvent>) =>
            stream Subscribe { reach: reach.clone() };
        resume(since: &StreamPoint, reach: &Reach) -> (Resumed, Stream<ThreadEvent>) =>
            stream Resume { since: since.clone(), reach: reach.clone() };
        servers() -> Watch<Vec<LocalServer>> => watch Servers {};
        automations() -> Watch<Vec<Automation>> => watch Automations {};
        lineage_changes() -> LineageChanges => changes LineageChanges {};
        browser_tabs() -> Watch<Vec<ServerBrowserTab>> => watch BrowserTabs {};
        browser_view(connection: &str, tab: &str, width: u16, height: u16) -> Stream<BrowserViewItem> =>
            items BrowserView { connection: connection.to_owned(), tab: tab.to_owned(), width, height };
        terminal_events(terminal: &str, cols: u16, rows: u16) -> Stream<TerminalEvent> =>
            items Terminal { terminal: terminal.to_owned(), cols, rows };
        command_output(item: ItemId) -> Stream<CommandOutputFrame> => items CommandOutput { item };
        linked_thread(environment: &str, thread: &str, through: Option<String>) -> Stream<LinkedThreadFrame> =>
            items LinkedThread { environment: environment.to_owned(), thread: thread.to_owned(), through };
    }

    pub async fn subscribe(&self) -> Result<(Snapshot, Stream<ThreadEvent>), String> {
        self.subscribe_through(&Reach::Start).await
    }

    pub async fn snapshot(&self) -> Result<Snapshot, String> {
        self.snapshot_through(&Reach::Start).await
    }

    pub async fn fork(&self, turn: u64, thread: Option<String>) -> Result<String, String> {
        let requested = thread.clone();
        let id: String = self
            .call(ThreadCall::Fork {
                turn,
                fresh: thread,
            })
            .await?;
        started_as(requested.as_deref(), id)
    }

    pub async fn side_chat(&self, thread: Option<String>) -> Result<String, String> {
        let requested = thread.clone();
        let id: String = self.call(ThreadCall::SideChat(thread)).await?;
        started_as(requested.as_deref(), id)
    }
}

#[derive(Clone)]
pub struct Git {
    host: Host,
    checkout: Checkout,
    branch_pulls: Arc<tokio::sync::Mutex<Option<(String, BranchPullRequests)>>>,
}

impl Git {
    fn new(host: Host, checkout: Checkout) -> Self {
        Self {
            host,
            checkout,
            branch_pulls: Arc::default(),
        }
    }

    pub(crate) async fn call<T: DeserializeOwned>(&self, call: GitCall) -> Result<T, String> {
        self.host
            .call(Call::Git {
                checkout: self.checkout.clone(),
                call,
            })
            .await
    }

    pub async fn watch(&self) -> Result<Stream<GitStatus>, String> {
        self.host
            .items(api::Stream::GitWatch(self.checkout.clone()))
            .await
    }

    pub async fn remote_branches(
        &self,
        query: &str,
        cursor: u64,
        limit: u64,
    ) -> Result<RemoteBranches, String> {
        let mut page = self.remote_branch_page(query, cursor, limit).await?;
        let mut known = self.branch_pulls.lock().await;
        let fresh = match known.as_ref() {
            Some((last, _)) => cursor == 0 && last == query,
            None => true,
        };
        if fresh {
            let mut pulls = self.branch_pull_requests().await?;
            self.host.inner.heads.apply(&mut pulls);
            *known = Some((query.to_owned(), pulls));
        } else if let Some((last, _)) = known.as_mut()
            && cursor == 0
        {
            query.clone_into(last);
        }
        if let Some((_, pulls)) = known.as_ref() {
            pulls.attach(&mut page);
        }
        Ok(page)
    }

    pub async fn verified_branch_links(&self, names: &[String]) -> Vec<crate::PullRequestSummary> {
        let candidates = {
            let known = self.branch_pulls.lock().await;
            let Some((_, pulls)) = known.as_ref() else {
                return Vec::new();
            };
            pulls.ambiguous_on(names)
        };
        self.host
            .inner
            .heads
            .verified(candidates, |number| self.pull_request(number))
            .await
    }

    pub async fn run(&self, request: GitActionRequest) -> Result<Stream<GitProgress>, String> {
        self.host
            .items(api::Stream::GitRun {
                checkout: self.checkout.clone(),
                request,
            })
            .await
    }
}
