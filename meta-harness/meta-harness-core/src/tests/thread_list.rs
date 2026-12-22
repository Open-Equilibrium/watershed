use serde_json::json;

use crate::HostThread;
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
    for change in [listed(7_000, 9_000), listed(7_001, 9_001)] {
        now.push(change);
        now.remove(0);
        in_order(&mut now);
        let lost = host.news(now.clone(), client.revision().as_deref());
        drop(lost);
    }
    let news = host.news(now.clone(), client.revision().as_deref());
    assert!(!news.partial, "a lost answer is followed by the whole list");
    assert_eq!(client.take(news), now);
}
