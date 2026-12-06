use liquid_app_runtime::{BuildCache, Built};

fn built(size: usize) -> Built {
    Built {
        code: "x".repeat(size),
        map: String::new(),
        imports: Vec::new(),
    }
}

#[test]
fn the_build_cache_never_exceeds_its_byte_cap_and_evicts_the_least_recently_used() {
    let mut cache = BuildCache::new(1000);
    cache.insert([1; 32], built(400));
    cache.insert([2; 32], built(400));
    assert!(cache.get(&[1; 32]).is_some());
    cache.insert([3; 32], built(400));
    assert!(cache.bytes() <= 1000);
    assert!(cache.get(&[2; 32]).is_none());
    assert!(cache.get(&[1; 32]).is_some());
    assert!(cache.get(&[3; 32]).is_some());
    cache.insert([4; 32], built(5000));
    assert!(cache.get(&[4; 32]).is_none());
    assert!(cache.bytes() <= 1000);
}

#[test]
fn an_entry_heavier_than_the_cap_is_served_but_not_kept_and_a_reinsert_replaces_its_entry() {
    let mut cache = BuildCache::new(100);
    assert!(cache.insert([9; 32], built(200)).code.len() == 200);
    assert!(cache.get(&[9; 32]).is_none());
    assert_eq!(cache.bytes(), 0);
    cache.insert([5; 32], built(40));
    cache.insert([5; 32], built(60));
    assert_eq!(cache.bytes(), built(60).weight());
    assert_eq!(cache.get(&[5; 32]).map(|value| value.code.len()), Some(60));
}
