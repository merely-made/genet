use super::super::sample::Sample;
use super::*;

#[derive(Default)]
struct WorkCounter(usize);
impl Hasher for WorkCounter {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 += bytes.len();
    }
}

fn key(text: &str, seed: &RandomState) -> ShapeKey {
    let input = Sample::new("", &[], text).shape_input();
    ShapeKey::new(Arc::new(input), seed)
}

#[test]
fn a_cloned_key_shares_its_input() {
    let seed = RandomState::new();
    let first = key("some text", &seed);
    let clone = first.clone();
    assert!(Arc::ptr_eq(&first.input, &clone.input));
    let equal = key("some text", &seed);
    assert!(!Arc::ptr_eq(&first.input, &equal.input));
    assert_eq!(first, equal);
    assert_eq!(seed.hash_one(&first), seed.hash_one(&equal));
}

fn value(key: &ShapeKey) -> Arc<ShapedText> {
    Arc::new(super::super::shaping::ShapeWorker::new().shape(key.input()))
}

fn assert_cache_invariants(cache: &ShapeCache) {
    let layout_bytes: usize = cache.entries.values().map(|(value, _)| value.bytes()).sum();
    let text_bytes: usize = cache.entries.keys().map(|key| key.input.text.len()).sum();
    assert_eq!(cache.layout_bytes(), layout_bytes);
    assert_eq!(cache.bytes(), text_bytes);
    assert_eq!(cache.len(), cache.entries.len());
    assert_eq!(cache.order.len(), cache.entries.len());
    for (key, (_, stamp)) in &cache.entries {
        let ordered = cache.order.get(stamp).expect("entry has an order slot");
        assert!(Arc::ptr_eq(key, ordered));
    }
}

#[test]
fn layout_budget_evicts_least_recently_used_entry_after_touch() {
    let seed = RandomState::new();
    let a = key("aaaaa", &seed);
    let b = key("bbbbb", &seed);
    let c = key("ccccc", &seed);
    let va = value(&a);
    let vb = value(&b);
    let vc = value(&c);
    let ca = va.bytes();
    let cb = vb.bytes();
    let cc = vc.bytes();
    assert!(ca > 0 && cb > 0 && cc > 0);
    let limit = (ca + cc).max(cb + cc).max(ca + cb);
    assert!(ca + cb + cc > limit);
    let mut cache = ShapeCache::default();
    cache.insert(a.clone(), va.clone(), 3, 100, limit);
    assert_cache_invariants(&cache);
    cache.insert(b.clone(), vb.clone(), 3, 100, limit);
    assert_cache_invariants(&cache);
    let evicted_active = cache.get(&b).unwrap();
    assert!(Arc::ptr_eq(&cache.get(&a).unwrap(), &va));
    assert_cache_invariants(&cache);
    cache.insert(c.clone(), vc.clone(), 3, 100, limit);
    assert_cache_invariants(&cache);
    assert!(cache.get(&b).is_none());
    assert!(Arc::ptr_eq(&cache.get(&a).unwrap(), &va));
    assert!(Arc::ptr_eq(&cache.get(&c).unwrap(), &vc));
    assert_eq!(cache.len(), 2);
    assert!(Arc::ptr_eq(&evicted_active, &vb));
    assert_eq!(evicted_active.bytes(), cb);
    assert_cache_invariants(&cache);
}

#[test]
fn retained_key_text_is_shared_and_touch_keeps_its_allocation() {
    let seed = RandomState::new();
    let lookup = key(&"long key ".repeat(1000), &seed);
    let mut cache = ShapeCache::default();
    cache.insert(lookup.clone(), value(&lookup), 2, usize::MAX, usize::MAX);
    assert_cache_invariants(&cache);
    let entry_text = cache.entries.keys().next().unwrap().input.text.as_ptr();
    let order_text = cache.order.values().next().unwrap().input.text.as_ptr();
    assert_eq!(entry_text, order_text, "indexes must share retained text");
    cache.get(&lookup).unwrap();
    assert_cache_invariants(&cache);
    assert_eq!(
        cache.order.values().next().unwrap().input.text.as_ptr(),
        entry_text,
        "touch must reuse retained text"
    );
}

#[test]
fn retention_replacement_collision_and_limits_keep_correct_results() {
    let seed = RandomState::new();
    let a = key("aaa", &seed);
    let mut b = key("bbbb", &seed);
    b.force_fingerprint_from(&a);
    let c = key("cc", &seed);
    let va = value(&a);
    let vb = value(&b);
    let vc = value(&c);
    let mut cache = ShapeCache::default();
    cache.insert(a.clone(), va.clone(), 2, 7, usize::MAX);
    assert_cache_invariants(&cache);
    cache.insert(b.clone(), vb.clone(), 2, 7, usize::MAX);
    assert_cache_invariants(&cache);
    assert_eq!((cache.len(), cache.bytes()), (2, 7));
    assert!(Arc::ptr_eq(&cache.get(&a).unwrap(), &va));
    cache.insert(c.clone(), vc.clone(), 2, 7, usize::MAX);
    assert_cache_invariants(&cache);
    assert!(cache.get(&b).is_none());
    assert_eq!((cache.len(), cache.bytes()), (2, 5));
    cache.insert(a.clone(), vb.clone(), 2, 7, usize::MAX);
    assert_cache_invariants(&cache);
    assert_eq!((cache.len(), cache.bytes()), (2, 5));
    assert!(Arc::ptr_eq(&cache.get(&a).unwrap(), &vb));
    cache.insert(b.clone(), vb.clone(), 2, 7, usize::MAX);
    assert_cache_invariants(&cache);
    assert!(cache.get(&c).is_none());
    assert_eq!((cache.len(), cache.bytes()), (2, 7));
    cache.insert(c.clone(), vc.clone(), 0, 7, usize::MAX);
    assert_cache_invariants(&cache);
    cache.insert(c.clone(), vc.clone(), 2, 0, usize::MAX);
    assert_cache_invariants(&cache);
    cache.insert(key("oversized", &seed), vc, 2, 7, usize::MAX);
    assert_cache_invariants(&cache);
    assert_eq!((cache.len(), cache.bytes()), (2, 7));
    cache.trim(0, 7, usize::MAX);
    assert_cache_invariants(&cache);
    assert_eq!((cache.len(), cache.bytes()), (0, 0));
}

#[test]
fn layout_budget_admits_evicts_and_rejects_replacements() {
    let seed = RandomState::new();
    let a = key("alpha", &seed);
    let b = key("beta beta", &seed);
    let va = value(&a);
    let vb = value(&b);
    let ca = va.bytes();
    let cb = vb.bytes();
    assert!(ca > 0 && cb > 0);
    let mut cache = ShapeCache::default();
    cache.insert(a.clone(), va.clone(), 2, 100, ca);
    assert_cache_invariants(&cache);
    assert_eq!(cache.layout_bytes(), ca);
    assert!(Arc::ptr_eq(&cache.get(&a).unwrap(), &va));
    cache.insert(b.clone(), vb.clone(), 2, 100, ca.max(cb));
    assert_cache_invariants(&cache);
    assert_eq!(cache.layout_bytes(), cb);
    assert!(cache.get(&a).is_none());
    assert!(Arc::ptr_eq(&cache.get(&b).unwrap(), &vb));
    cache.insert(b.clone(), va.clone(), 2, 100, ca);
    assert_cache_invariants(&cache);
    assert_eq!(cache.layout_bytes(), ca);
    assert!(Arc::ptr_eq(&cache.get(&b).unwrap(), &va));
    cache.insert(b.clone(), vb.clone(), 2, 100, ca.max(cb));
    assert_cache_invariants(&cache);
    assert_eq!(cache.layout_bytes(), cb);
    assert!(Arc::ptr_eq(&cache.get(&b).unwrap(), &vb));
    cache.insert(b.clone(), vb.clone(), 2, 100, cb - 1);
    assert_cache_invariants(&cache);
    assert_eq!((cache.len(), cache.layout_bytes()), (0, 0));
    assert_eq!(vb.bytes(), cb);
    for _ in 0..3 {
        cache.insert(a.clone(), va.clone(), 2, 100, usize::MAX);
        assert_cache_invariants(&cache);
        cache.insert(b.clone(), vb.clone(), 2, 100, usize::MAX);
        assert_cache_invariants(&cache);
        assert_eq!(cache.layout_bytes(), ca + cb);
        cache.trim(2, 100, ca.max(cb));
        assert_cache_invariants(&cache);
        assert!(cache.layout_bytes() <= ca.max(cb));
        cache.clear();
        assert_cache_invariants(&cache);
        assert_eq!(
            (cache.len(), cache.bytes(), cache.layout_bytes()),
            (0, 0, 0)
        );
    }
}

#[test]
fn limits_disable_and_trim_retention_independently() {
    let seed = RandomState::new();
    let k = key("distinct text", &seed);
    let v = value(&k);
    let charge = v.bytes();
    assert!(charge > 0);
    let mut cache = ShapeCache::default();
    for (entries, text, layout) in [
        (0, 100, charge),
        (1, 0, charge),
        (1, 100, 0),
        (1, 2, charge),
        (1, 100, charge - 1),
    ] {
        cache.insert(k.clone(), v.clone(), entries, text, layout);
        assert_cache_invariants(&cache);
        assert_eq!((cache.len(), cache.layout_bytes()), (0, 0));
    }
    for (entries, text, layout) in [
        (0, 100, charge),
        (1, 0, charge),
        (1, 100, 0),
        (1, 2, charge),
        (1, 100, charge - 1),
    ] {
        cache.insert(k.clone(), v.clone(), 1, 100, charge);
        assert_cache_invariants(&cache);
        assert_eq!(cache.layout_bytes(), charge);
        cache.trim(entries, text, layout);
        assert_cache_invariants(&cache);
        assert_eq!(
            (cache.len(), cache.bytes(), cache.layout_bytes()),
            (0, 0, 0)
        );
    }
}

#[test]
fn admission_handles_arithmetic_boundary_without_overflow() {
    assert!(fits(usize::MAX - 5, 5, usize::MAX));
    assert!(!fits(usize::MAX - 5, 6, usize::MAX));
    assert!(!fits(usize::MAX, 0, usize::MAX - 1));
}

#[test]
fn repeated_key_hashes_do_not_scan_complete_text() {
    let seed = RandomState::new();
    let key = key(&"text payload ".repeat(1000), &seed);
    let mut counter = WorkCounter::default();
    for _ in 0..10 {
        key.hash(&mut counter);
    }
    assert!(counter.0 <= 160, "hashed {} bytes", counter.0);
}

#[test]
fn repeated_map_operations_do_not_scan_complete_text() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[derive(Clone)]
    struct CountingBuild(Arc<AtomicUsize>);
    struct CountingHash {
        inner: std::collections::hash_map::DefaultHasher,
        bytes: Arc<AtomicUsize>,
    }
    impl Hasher for CountingHash {
        fn finish(&self) -> u64 {
            self.inner.finish()
        }
        fn write(&mut self, bytes: &[u8]) {
            self.bytes.fetch_add(bytes.len(), Ordering::Relaxed);
            self.inner.write(bytes);
        }
    }
    impl BuildHasher for CountingBuild {
        type Hasher = CountingHash;
        fn build_hasher(&self) -> Self::Hasher {
            CountingHash {
                inner: Default::default(),
                bytes: self.0.clone(),
            }
        }
    }
    let seed = RandomState::new();
    let key = key(&"text payload ".repeat(1000), &seed);
    let bytes = Arc::new(AtomicUsize::new(0));
    let mut map = HashMap::with_hasher(CountingBuild(bytes.clone()));
    for value in 0..4 {
        assert_eq!(map.insert(key.clone(), value), None);
        assert_eq!(map.get(&key), Some(&value));
        assert_eq!(map.remove(&key), Some(value));
        assert_eq!(map.insert(key.clone(), value + 10), None);
        assert_eq!(map.get(&key), Some(&(value + 10)));
        assert_eq!(map.remove(&key), Some(value + 10));
    }
    let work = bytes.load(Ordering::Relaxed);
    assert!(work > 0 && work <= 512, "map hashed {work} bytes");
}
