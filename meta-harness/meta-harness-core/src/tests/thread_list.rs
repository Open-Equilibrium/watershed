use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use crate::HostThread;
use crate::api::UNKNOWN_REQUEST;
use crate::remote::Host;
use crate::thread_list::{ThreadList, ThreadNews, in_order};

fn listed(id: usize, updated: u64) -> HostThread {
    HostThread {
        root: "/repo".to_owned(),
        thread: crate::host::thread_summary(
            &json!({"id": format!("t{id}"), "title": format!("Thread {id}"),
                "updatedAt": crate::t3::iso(updated)}),
            None,
        ),
    }
}

fn sent(news: &ThreadNews) -> ThreadNews {
    serde_json::from_str(&serde_json::to_string(news).unwrap()).unwrap()
}

#[test]
fn a_client_told_only_the_news_holds_the_same_list_as_the_host() {
    let (mut host, mut client) = (ThreadList::default(), ThreadList::default());
    let mut now: Vec<HostThread> = (0..300).map(|n| listed(n, 1_000)).collect();
    in_order(&mut now);
    let news = host.news(now.clone(), client.revision().as_deref());
    assert_eq!((news.partial, news.threads.len()), (false, 300));
    assert_eq!(client.take(sent(&news)), now);
    for step in 0..60_usize {
        now.retain(|known| step % 7 != 3 || known.thread.id != format!("t{step}"));
        now.retain(|known| known.thread.id != format!("t{}", step * 5));
        now.push(listed(step * 5, 2_000 + (step as u64 % 4)));
        now.push(listed(1_000 + step, 1_000));
        in_order(&mut now);
        let news = host.news(now.clone(), client.revision().as_deref());
        assert!(news.partial && news.threads.len() <= 2, "{step}");
        assert_eq!(client.take(sent(&news)), now, "{step}");
    }
    let news = host.news(now.clone(), client.revision().as_deref());
    assert_eq!((news.threads.len(), news.removed.len()), (0, 0));
    client.take(news);
    for (lost, first) in [(1, 7_000), (2, 8_000)] {
        for id in first..=first + lost {
            now.push(listed(id, 2_000 + id as u64));
            now.remove(0);
            in_order(&mut now);
            let news = host.news(now.clone(), client.revision().as_deref());
            if id == first + lost {
                assert!(!news.partial, "{lost} lost answers bring the whole list");
                assert_eq!(client.take(sent(&news)), now, "{lost}");
            }
        }
    }
}

#[tokio::test]
async fn a_host_that_knows_no_news_still_lists_its_threads_and_finds_projects() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let request: Value = serde_json::from_str(&text).unwrap();
            let id = &request["id"];
            log.lock().unwrap().push(request["call"].to_string());
            let reply = match request.to_string() {
                asked if asked.contains("_since") || asked.contains("find") => {
                    json!({"id": id, "error": format!("{UNKNOWN_REQUEST}: unknown variant")})
                }
                asked if asked.contains("project") => json!({"id": id, "ok": []}),
                _ => json!({"id": id, "ok": [listed(1, 1_000)]}),
            };
            let reply = Message::Text(reply.to_string().into());
            socket.send(reply).await.unwrap();
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    for _ in 0..2 {
        assert_eq!(host.threads().await.unwrap(), [listed(1, 1_000)]);
    }
    for _ in 0..2 {
        host.project(std::path::Path::new("/repo")).await.unwrap();
    }
    let asked = asked.lock().unwrap().join("\n");
    assert_eq!(asked.matches("_since").count(), 1, "{asked}");
    assert_eq!(asked.matches("find").count(), 1, "{asked}");
    assert_eq!(asked.matches("project").count(), 3, "{asked}");
}
