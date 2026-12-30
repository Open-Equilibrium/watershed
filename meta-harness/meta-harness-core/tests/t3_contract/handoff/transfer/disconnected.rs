use super::*;
use meta_harness_core::harness::{mutation, within};
use tokio::sync::oneshot;

enum Change {
    Delete,
    Conditional,
    Move(PathBuf),
}

async fn disconnect(home: &Path, root: &Path, thread: &str, change: Change) -> oneshot::Sender<()> {
    let (sent, mut release) = mutation::hold(thread);
    let (home, root, thread) = (home.to_owned(), root.to_owned(), thread.to_owned());
    tokio::task::spawn_blocking(move || {
        let client = tokio::runtime::Runtime::new().unwrap();
        let caller = client.spawn(async move {
            let host = remote::Host::connect(&home, "requester").await.unwrap();
            let project = host.project(&root).await.unwrap();
            match change {
                Change::Delete => {
                    let mut listed = project.threads().await.unwrap().into_iter();
                    let item = listed.find(|listed| listed.id == thread).unwrap();
                    project.delete(&item, true).await.unwrap();
                }
                Change::Conditional => {
                    project.delete_unused(&thread).await.unwrap();
                }
                Change::Move(to) => {
                    project.move_thread(&thread, to.to_str()).await.unwrap();
                }
            }
        });
        client
            .block_on(within("the mutation reaches the T3 queue", sent))
            .unwrap();
        assert!(!caller.is_finished());
        client.shutdown_background();
    })
    .await
    .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(1), release.closed()).await;
    release
}

#[tokio::test(flavor = "multi_thread")]
async fn deletion_finishes_local_bookkeeping() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let owned = project
        .start(start("append one", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&owned, completed(1)).await;
    let listed = project.threads().await.unwrap();
    let item = listed.iter().find(|t| t.id == owned.id()).unwrap();
    let folder = item.worktree.as_ref().unwrap();
    assert!(project.only_thread_in_worktree(item).await.unwrap());
    let release = disconnect(&home, &repo, owned.id(), Change::Delete).await;
    settle("T3 deletes independently of the caller", async || {
        project
            .threads()
            .await
            .unwrap()
            .iter()
            .all(|t| t.id != owned.id())
            .then_some(())
    })
    .await;
    assert!(folder.exists());
    release
        .send(())
        .expect("the service kept the dispatched operation");
    let db = rusqlite::Connection::open(home.join("meta-harness.sqlite")).unwrap();
    within("the orphan worktree and local record were removed", async {
        loop {
            let kept: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM thread_start WHERE thread=?1)",
                    [owned.id()],
                    |r| r.get(0),
                )
                .unwrap();
            if !folder.exists() && !kept {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relocation_keeps_admission_waiting_for_its_result() {
    let pair = Pair::moved().await;
    let (dir, thread, target) = (&pair.dir, &pair.thread, &pair.target);
    let current = target.project(&pair.repo).await.unwrap();
    wait(&current.open(thread).await.unwrap(), completed(1)).await;
    let destination = dir.path().join("intermediate");
    seed_repo(&destination);
    target.project(&destination).await.unwrap();
    settle("the imported thread can move", async || {
        match current.move_thread(thread, destination.to_str()).await {
            Ok(()) => Some(()),
            Err(error) if error.contains("checkpoint") || error.contains("current work") => None,
            Err(error) => panic!("{error}"),
        }
    })
    .await;
    let other = dir.path().join("elsewhere");
    seed_repo(&other);
    let project = target.project(&other).await.unwrap();
    let moving = Change::Move(other.clone());
    let release = disconnect(&pair.there, &destination, thread, moving).await;
    settle("T3 moved the thread", async || {
        let listed = project.threads().await.unwrap();
        listed.iter().any(|t| t.id == *thread).then_some(())
    })
    .await;
    let profile = news_carry();
    let admission = pair.send("after-move", &profile);
    tokio::pin!(admission);
    let early = tokio::time::timeout(Duration::from_secs(3), &mut admission).await;
    let state = recorded(&pair.db, "after-move");
    release
        .send(())
        .expect("the service kept the dispatched operation");
    assert_eq!(state, None);
    assert!(early.is_err());
    within("the move releases admission", admission)
        .await
        .unwrap();
    assert_eq!(Path::new(&target.agents().await.unwrap()[0].root), other);
}

#[tokio::test(flavor = "multi_thread")]
async fn conditional_deletion_keeps_recovery_waiting_for_its_result() {
    interrupted_job(Interrupt::ConditionalDelete).await;
}

pub(super) async fn recover_after_delete(pair: &Pair) -> (Service, remote::Host) {
    let started = lifecycle::pause_origin_check(&pair.there).await;
    settle("recovery opened the destination", async || {
        let checking = pair.there.join("wait-for-delete.checking");
        checking.exists().then_some(())
    })
    .await;
    let release = disconnect(&pair.there, &pair.repo, &pair.thread, Change::Conditional).await;
    std::fs::write(pair.there.join("wait-for-delete.done"), []).unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let state = recorded(&pair.db, "pending");
    release
        .send(())
        .expect("the service kept the dispatched operation");
    assert_eq!(state.as_deref(), Some("pending"));
    started
}
