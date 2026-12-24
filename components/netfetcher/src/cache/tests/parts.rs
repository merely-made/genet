use super::*;

fn on(site: &str, url: &str) -> CacheKey {
    CacheKey::new(site.to_owned(), &url.parse().unwrap(), false, true)
}

fn entries() -> [CacheKey; 6] {
    [
        on("https://news.example", "https://news.example/today"),
        on("https://news.example", "https://www.news.example/a.css"),
        on("https://news.example", "https://cdn.example/a.js"),
        on("https://shop.example", "https://cdn.example/a.js"),
        on("https://shop.example", "https://img.news.example/logo"),
        on("http://news.example", "http://news.example/today"),
    ]
}

async fn left(cache: &dyn HttpCache) -> Vec<usize> {
    let mut found = Vec::new();
    for (at, key) in entries().iter().enumerate() {
        if !cache.get(key).await.is_empty() {
            found.push(at);
        }
    }
    found
}

fn cases() -> [(CachePart, &'static [usize]); 5] {
    [
        (CachePart::site("news.example"), &[3]),
        (CachePart::site("https://news.example"), &[3]),
        (CachePart::site("cdn.example"), &[0, 1, 4, 5]),
        (
            CachePart::host("cdn.example", "https://news.example"),
            &[0, 1, 3, 4, 5],
        ),
        (
            CachePart::host("news.example", "https://news.example"),
            &[1, 2, 3, 4],
        ),
    ]
}

#[tokio::test]
async fn one_part_of_the_memory_cache_is_forgotten() {
    for (part, stays) in cases() {
        let cache = InMemoryHttpCache::new();
        for key in entries() {
            cache.put(&key, held("body"));
        }
        let one = cache.bytes() / 6;
        cache.forget(part);
        assert_eq!(left(&cache).await, stays, "{part:?}");
        assert_eq!(cache.bytes(), one * stays.len() as u64);
    }
}

#[tokio::test]
async fn one_part_of_the_disk_cache_is_forgotten_at_once_and_for_good() {
    for (part, stays) in cases() {
        let folder = tempfile::tempdir().unwrap();
        {
            let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
            for (at, key) in entries().iter().enumerate() {
                cache.put(key, held("body"));
                if at == 2 {
                    cache.flush();
                }
            }
            cache.forget(part);
            assert_eq!(left(&cache).await, stays, "at once {part:?}");
            cache.flush();
            assert_eq!(left(&cache).await, stays, "written {part:?}");
        }
        let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
        cache.flush();
        assert_eq!(left(&cache).await, stays, "opened again {part:?}");
        assert_eq!(cache.bytes(), 4096 * stays.len() as u64);
    }
}

#[tokio::test]
async fn what_comes_after_the_forgetting_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
    let [page, ..] = entries();
    cache.put(&page, held("old"));
    cache.flush();
    cache.forget(CachePart::site("news.example"));
    cache.put(&page, held("new"));
    assert_eq!(bodies(&cache.get(&page).await), [b"new"]);
    cache.flush();
    assert_eq!(bodies(&cache.get(&page).await), [b"new"]);
}

#[test]
fn an_entry_name_can_be_read_back() {
    let [first, second, ..] = entries();
    let name = first.name();
    assert_eq!(name.to_string().parse(), Ok(name));
    assert_ne!(name, second.name());
    for wrong in ["", "CACHEDIR.TAG", &"0".repeat(63), &"g".repeat(64)] {
        assert_eq!(wrong.parse::<EntryName>(), Err(()), "{wrong}");
    }
    let signed_in = CacheKey {
        credentials: false,
        ..first.clone()
    };
    assert_ne!(signed_in.name(), name);
}
