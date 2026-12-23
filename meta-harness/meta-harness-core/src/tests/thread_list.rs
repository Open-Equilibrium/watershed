use serde_json::json;

use crate::HostThread;
use crate::thread_list::{ThreadLedger, ThreadList, ThreadNews, in_order};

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
    let (mut host, mut client) = (ThreadLedger::default(), ThreadList::default());
    let mut away = ThreadList::default();
    let mut now: Vec<HostThread> = (0..300).map(|n| listed(n, 1_000)).collect();
    in_order(&mut now);
    let news = host.news(now.clone(), client.revision().as_deref());
    assert_eq!((news.partial, news.threads.len()), (false, 300));
    assert_eq!(client.take(sent(&news)), now);
    away.take(news);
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
    assert_eq!(client.take(sent(&news)), now);
    for (lost, first) in [(1, 7_000), (2, 8_000)] {
        for id in first..=first + lost {
            now.push(listed(id, 2_000 + id as u64));
            now.remove(0);
            in_order(&mut now);
            let news = host.news(now.clone(), client.revision().as_deref());
            if id == first + lost {
                assert!(news.partial, "{lost} lost answers cost only their news");
                assert_eq!(news.threads.len(), 1, "what came and went is not told");
                assert_eq!(client.take(sent(&news)), now, "{lost}");
            }
        }
    }
    let news = host.news(now.clone(), away.revision().as_deref());
    assert!(news.partial, "every client has its own place in one list");
    assert_eq!(away.take(sent(&news)), now);
    let restarted = ThreadLedger::default().news(now.clone(), client.revision().as_deref());
    assert!(!restarted.partial, "another host's revision says nothing");
    assert_eq!(client.take(restarted), now);
}

#[test]
fn a_client_away_for_more_removals_than_the_host_remembers_gets_the_whole_list() {
    let (mut host, mut client) = (ThreadLedger::default(), ThreadList::default());
    client.take(host.news(vec![listed(0, 1_000)], None));
    for id in 1..=1_100 {
        host.news(vec![listed(id, 1_000)], None);
    }
    let now = vec![listed(1_100, 1_000)];
    let news = host.news(now.clone(), client.revision().as_deref());
    assert!(!news.partial);
    assert_eq!(client.take(news), now);
}
