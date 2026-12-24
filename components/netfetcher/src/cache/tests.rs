mod parts;

use super::directives::{Directives, delta_seconds};
use super::rules::{self, Verdict};
use super::*;

const SENT: &str = "Wed, 01 Jul 2026 10:00:00 GMT";
const HOUR_LATER: &str = "Wed, 01 Jul 2026 11:00:00 GMT";
const TEN_DAYS_BEFORE: &str = "Sun, 21 Jun 2026 10:00:00 GMT";
const LONG_BEFORE: &str = "Sat, 01 Jul 2000 10:00:00 GMT";

fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

fn sent() -> SystemTime {
    httpdate::parse_http_date(SENT).unwrap()
}

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn answer(status: u16, headers: &[(&str, &str)]) -> StoredResponse {
    rules::stored(status, &fields(headers), &[], sent(), sent())
}

fn held(body: &str) -> StoredResponse {
    StoredResponse {
        body: Bytes::copy_from_slice(body.as_bytes()),
        ..answer(200, &[("cache-control", "max-age=300")])
    }
}

fn key(url: &str) -> CacheKey {
    CacheKey::new(
        "https://site.example".to_owned(),
        &url.parse().unwrap(),
        false,
        false,
    )
}

fn numbered(number: usize) -> CacheKey {
    key(&format!("https://site.example/{number}"))
}

fn bodies(found: &[StoredResponse]) -> Vec<&[u8]> {
    found.iter().map(|held| held.body.as_ref()).collect()
}

#[test]
fn directives_are_read_across_lines_quotes_and_letter_case() {
    let headers = fields(&[
        (
            "Cache-Control",
            "Max-Age=\"60\", no-cache=\"set-cookie, x-a\"",
        ),
        ("cache-control", "max-age=5, , PRIVATE"),
    ]);
    let read = Directives::of(&headers);
    assert_eq!(read.seconds("max-age"), Some(seconds(60)));
    assert!(read.has("no-cache") && !read.has_bare("no-cache"));
    let named: Vec<&str> = read.fields("no-cache").collect();
    assert_eq!(named, ["set-cookie", "x-a"]);
    assert!(read.has_bare("private") && !read.has("public"));
    for (text, value) in [
        ("0", Some(0)),
        (" 7 ", Some(7)),
        ("99999999999999999999999", Some(1 << 31)),
        ("-1", None),
        ("1.5", None),
        ("", None),
    ] {
        assert_eq!(delta_seconds(text), value, "{text:?}");
    }
    let unreadable = fields(&[("cache-control", "max-age=soon")]);
    assert_eq!(
        Directives::of(&unreadable).seconds("max-age"),
        Some(Duration::ZERO)
    );
}

#[test]
fn an_answer_lasts_as_long_as_it_states_or_a_tenth_of_its_age() {
    let day = 24 * 60 * 60;
    for (status, headers, lasts) in [
        (200, vec![("cache-control", "max-age=60")], 60),
        (
            200,
            vec![("cache-control", "max-age=60"), ("expires", HOUR_LATER)],
            60,
        ),
        (200, vec![("expires", HOUR_LATER)], 3600),
        (
            200,
            vec![("cache-control", "s-maxage=60"), ("expires", HOUR_LATER)],
            3600,
        ),
        (
            200,
            vec![("expires", "0"), ("last-modified", TEN_DAYS_BEFORE)],
            0,
        ),
        (200, vec![("last-modified", TEN_DAYS_BEFORE)], day),
        (200, vec![("last-modified", LONG_BEFORE)], 7 * day),
        (404, vec![("last-modified", TEN_DAYS_BEFORE)], day),
        (201, vec![("last-modified", TEN_DAYS_BEFORE)], 0),
        (
            201,
            vec![
                ("last-modified", TEN_DAYS_BEFORE),
                ("cache-control", "public"),
            ],
            day,
        ),
        (200, vec![], 0),
    ] {
        let mut all = headers.clone();
        all.push(("date", SENT));
        assert_eq!(
            rules::lifetime(&answer(status, &all)),
            seconds(lasts),
            "{status} {headers:?}"
        );
    }
}

#[test]
fn an_answer_is_as_old_as_its_clock_its_age_field_and_the_wait_say() {
    let of = |headers: &[(&str, &str)], wait| {
        let received = sent() + seconds(100);
        let stored = rules::stored(
            200,
            &fields(headers),
            &[],
            received - seconds(wait),
            received,
        );
        rules::age(&stored, received + seconds(5))
    };
    assert_eq!(of(&[], 0), seconds(5));
    assert_eq!(of(&[("date", SENT)], 0), seconds(105));
    assert_eq!(of(&[("age", "30")], 4), seconds(39));
    assert_eq!(of(&[("age", "300"), ("date", SENT)], 4), seconds(309));
    assert_eq!(of(&[("date", HOUR_LATER)], 0), seconds(5));
}

#[test]
fn a_request_narrows_or_widens_what_it_takes() {
    use Verdict::{Revalidate, Use};
    let lasting = "max-age=100";
    let strict = "max-age=100, must-revalidate";
    for (stated, asked, after, verdict) in [
        (lasting, "", 99, Use),
        (lasting, "", 100, Revalidate),
        (lasting, "max-age=50", 50, Use),
        (lasting, "max-age=50", 51, Revalidate),
        (lasting, "min-fresh=20", 79, Use),
        (lasting, "min-fresh=20", 80, Revalidate),
        (lasting, "max-stale=20", 120, Use),
        (lasting, "max-stale=20", 121, Revalidate),
        (lasting, "max-stale", 100_000, Use),
        (strict, "max-stale", 101, Revalidate),
        (lasting, "no-cache", 0, Revalidate),
        ("max-age=100, no-cache", "", 0, Revalidate),
        ("max-age=100, no-cache=\"x-a\"", "", 0, Use),
    ] {
        let stored = answer(200, &[("cache-control", stated)]);
        let request = fields(&[("cache-control", asked)]);
        let request = if asked.is_empty() {
            Vec::new()
        } else {
            request
        };
        assert_eq!(
            rules::judge(&stored, &request, sent() + seconds(after)),
            verdict,
            "{stated:?}, asked with {asked:?} after {after} s"
        );
    }
    let stored = answer(200, &[("cache-control", lasting)]);
    let pragma = fields(&[("pragma", "no-cache")]);
    assert_eq!(rules::judge(&stored, &pragma, sent()), Revalidate);
    let both = fields(&[("pragma", "no-cache"), ("cache-control", "max-age=60")]);
    assert_eq!(rules::judge(&stored, &both, sent()), Use);
}

#[test]
fn only_answers_that_may_be_kept_are() {
    let fresh = fields(&[("cache-control", "max-age=60")]);
    let silent: Vec<(String, String)> = Vec::new();
    for status in [200, 203, 204, 300, 301, 308, 404, 405, 410, 414, 501] {
        assert!(rules::is_storable(status, &silent), "{status}");
    }
    for status in [201, 302, 303, 307, 403, 500, 502, 503] {
        assert!(!rules::is_storable(status, &silent), "{status}");
        assert!(rules::is_storable(status, &fresh), "{status}");
    }
    for status in [100, 206, 304] {
        assert!(!rules::is_storable(status, &fresh), "{status}");
    }
    let refused = fields(&[("cache-control", "no-store")]);
    assert!(!rules::is_storable(200, &refused));
}

#[test]
fn headers_of_one_connection_and_named_ones_are_left_out() {
    let stored = answer(
        200,
        &[
            ("Set-Cookie", "a=b"),
            ("Connection", "close, X-Hop"),
            ("x-hop", "1"),
            ("cache-control", "no-cache=\"x-secret\""),
            ("X-Secret", "2"),
            ("Alt-Svc", "h3=\":443\""),
            ("Strict-Transport-Security", "max-age=1"),
            ("content-type", "text/css"),
        ],
    );
    let names: Vec<&str> = stored
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["cache-control", "content-type"]);
}

#[test]
fn an_unchanged_answer_takes_the_news_but_keeps_what_describes_its_body() {
    let mut stored = answer(
        200,
        &[
            ("date", TEN_DAYS_BEFORE),
            ("age", "1000"),
            ("cache-control", "max-age=1"),
            ("content-length", "5"),
            ("etag", "\"v1\""),
        ],
    );
    let news = fields(&[
        ("Cache-Control", "max-age=60"),
        ("Content-Length", "0"),
        ("Set-Cookie", "a=b"),
    ]);
    rules::freshen(&mut stored, &news, &[], sent(), sent());
    let mut held = stored.headers.clone();
    held.sort();
    assert_eq!(
        held,
        fields(&[
            ("Cache-Control", "max-age=60"),
            ("content-length", "5"),
            ("etag", "\"v1\""),
        ])
    );
    assert_eq!(rules::age(&stored, sent()), Duration::ZERO);
}

#[test]
fn a_new_answer_replaces_the_one_for_the_same_headers_and_four_stay() {
    let speaking = |tongue: &str, body: &'static str| {
        let request = fields(&[("accept-language", tongue)]);
        let varies = fields(&[("vary", "Accept-Encoding, Accept-Language")]);
        StoredResponse {
            body: Bytes::from_static(body.as_bytes()),
            ..rules::stored(200, &varies, &request, sent(), sent())
        }
    };
    let mut all = Vec::new();
    for (tongue, body) in [
        ("en", "1"),
        ("fr", "2"),
        ("en", "3"),
        ("de", "4"),
        ("it", "5"),
        ("es", "6"),
    ] {
        variants::add(&mut all, speaking(tongue, body));
    }
    assert_eq!(bodies(&all), [b"6", b"5", b"4", b"3"]);
    let ask = |headers: &[(&str, &str)]| choose(all.clone(), &fields(headers));
    let same = ask(&[("Accept-Language", " en ")]).unwrap();
    assert!(same.matches && same.stored.body.as_ref() == b"3");
    assert!(ask(&[("accept-language", "fr")]).is_none());
    assert!(ask(&[]).is_none());
    let never_alike = answer(200, &[("vary", "accept, *")]);
    let found = choose(vec![never_alike], &[]).unwrap();
    assert!(!found.matches);
}

#[test]
fn a_part_is_cut_as_the_range_says() {
    let stored = held("0123456789");
    let cut = |range: &str| {
        part_of(&stored, &fields(&[("range", range)])).map(|part| {
            let place = header(&part.headers, "content-range").unwrap().to_owned();
            (String::from_utf8(part.body.to_vec()).unwrap(), place)
        })
    };
    let part = |body: &str, place: &str| Some((body.to_owned(), place.to_owned()));
    assert_eq!(cut("bytes=0-0"), part("0", "bytes 0-0/10"));
    assert_eq!(cut("bytes=8-"), part("89", "bytes 8-9/10"));
    assert_eq!(cut("bytes=-3"), part("789", "bytes 7-9/10"));
    assert_eq!(cut("bytes=5-500"), part("56789", "bytes 5-9/10"));
    for refused in [
        "bytes=10-",
        "bytes=0-1,3-4",
        "lines=0-1",
        "bytes=4-2",
        "bytes=-",
    ] {
        assert_eq!(cut(refused), None, "{refused}");
    }
}

#[test]
fn a_site_is_a_scheme_and_a_name_someone_can_register() {
    let site = |url: &str| site_of(&url.parse().unwrap());
    assert_eq!(site("https://a.b.co.uk/x"), Some("https://b.co.uk".into()));
    assert_eq!(site("http://b.co.uk:81/"), Some("http://b.co.uk".into()));
    assert_eq!(
        site("http://127.0.0.1:8000/"),
        Some("http://127.0.0.1".into())
    );
    assert_eq!(
        site("http://localhost:8000/"),
        Some("http://localhost".into())
    );
    assert_eq!(site("file:///home/me/notes.html"), None);
    assert_eq!(site("about:blank"), None);
}

#[tokio::test]
async fn the_memory_cache_drops_what_was_used_longest_ago() {
    let entry = held(&"x".repeat(1000));
    let limit = entry.weight() * 4;
    let cache = InMemoryHttpCache::with_limit(limit);
    for number in 0..4 {
        cache.put(&numbered(number), entry.clone());
    }
    assert_eq!(cache.get(&numbered(0)).await.len(), 1);
    cache.put(&numbered(4), entry.clone());
    assert!(cache.bytes() <= limit);
    assert_eq!(cache.get(&numbered(1)).await.len(), 0);
    assert_eq!(cache.get(&numbered(0)).await.len(), 1);
    assert_eq!(cache.get(&numbered(4)).await.len(), 1);
    cache.put(&numbered(0), held(&"x".repeat(10_000)));
    assert_eq!(cache.get(&numbered(0)).await.len(), 0, "too large to keep");
    cache.set_limit(0);
    assert!(!cache.enabled());
    assert_eq!(cache.bytes(), 0);
}

#[tokio::test]
async fn the_disk_cache_reads_what_is_not_written_yet_and_what_was_before() {
    let folder = tempfile::tempdir().unwrap();
    let speaking = |tongue: &str, body: &'static str| StoredResponse {
        body: Bytes::from_static(body.as_bytes()),
        ..rules::stored(
            200,
            &fields(&[("vary", "x-tongue")]),
            &fields(&[("x-tongue", tongue)]),
            sent(),
            sent(),
        )
    };
    let first = speaking("en", "hello");
    {
        let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
        cache.put(&numbered(1), first.clone());
        assert_eq!(cache.get(&numbered(1)).await, std::slice::from_ref(&first));
        cache.flush();
        assert_eq!(cache.get(&numbered(1)).await, std::slice::from_ref(&first));
        assert!(cache.bytes() > 0);
    }
    let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
    assert_eq!(cache.get(&numbered(1)).await, [first]);
    cache.put(&numbered(1), speaking("fr", "bonjour"));
    assert_eq!(
        bodies(&cache.get(&numbered(1)).await),
        [&b"bonjour"[..], b"hello"]
    );
    cache.put(&numbered(1), speaking("en", "hi"));
    cache.flush();
    assert_eq!(
        bodies(&cache.get(&numbered(1)).await),
        [&b"hi"[..], b"bonjour"]
    );
    cache.remove(&numbered(1));
    assert!(cache.get(&numbered(1)).await.is_empty());
    cache.flush();
    assert!(cache.get(&numbered(1)).await.is_empty());
    assert_eq!(cache.bytes(), 0);
}

#[tokio::test]
async fn the_disk_cache_stays_under_its_limit() {
    let folder = tempfile::tempdir().unwrap();
    let limit = 5 * 4096;
    let cache = DiskHttpCache::open(folder.path(), limit).unwrap();
    for number in 0..20 {
        cache.put(&numbered(number), held(&"x".repeat(3000)));
        cache.flush();
        assert!(cache.bytes() <= limit, "after {number}");
    }
    let on_disk: u64 = std::fs::read_dir(folder.path())
        .unwrap()
        .map(|file| file.unwrap())
        .filter(|file| file.file_name() != "CACHEDIR.TAG")
        .map(|file| file.metadata().unwrap().len().next_multiple_of(4096))
        .sum();
    assert_eq!(on_disk, cache.bytes());
    assert_eq!(cache.get(&numbered(19)).await.len(), 1);
    assert_eq!(cache.get(&numbered(0)).await.len(), 0);
    cache.set_limit(0);
    cache.flush();
    assert_eq!(cache.bytes(), 0);
    assert!(!cache.enabled());
}

#[tokio::test]
async fn clearing_empties_the_disk_cache_and_leaves_other_files_alone() {
    let folder = tempfile::tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, b"mine").unwrap();
    let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
    cache.put(&numbered(1), held("one"));
    cache.flush();
    assert!(cache.bytes() > 0);
    cache.put(&numbered(2), held("two"));
    cache.clear();
    assert_eq!(cache.bytes(), 0);
    assert!(cache.get(&numbered(1)).await.is_empty());
    assert!(cache.get(&numbered(2)).await.is_empty());
    cache.put(&numbered(3), held("three"));
    assert_eq!(cache.get(&numbered(3)).await.len(), 1);
    cache.flush();
    assert!(cache.get(&numbered(1)).await.is_empty());
    assert_eq!(cache.get(&numbered(3)).await.len(), 1);
    assert_eq!(std::fs::read(&notes).unwrap(), b"mine");
}

#[tokio::test]
async fn a_damaged_file_is_dropped_instead_of_shown() {
    let folder = tempfile::tempdir().unwrap();
    let cache = DiskHttpCache::open(folder.path(), 1 << 20).unwrap();
    let file = || {
        std::fs::read_dir(folder.path())
            .unwrap()
            .map(|file| file.unwrap().path())
            .find(|path| path.file_name().is_some_and(|name| name != "CACHEDIR.TAG"))
    };
    for damage in [
        |bytes: &mut Vec<u8>| *bytes.last_mut().unwrap() ^= 1,
        |bytes: &mut Vec<u8>| bytes.truncate(bytes.len() - 1),
        |bytes: &mut Vec<u8>| bytes[4] = 9,
        |bytes: &mut Vec<u8>| bytes.clear(),
    ] {
        cache.put(&numbered(1), held("whole"));
        cache.flush();
        let path = file().expect("a written file");
        let mut bytes = std::fs::read(&path).unwrap();
        damage(&mut bytes);
        std::fs::write(&path, bytes).unwrap();
        assert!(cache.get(&numbered(1)).await.is_empty());
        assert_eq!(file(), None);
    }
    cache.put(&numbered(1), held("whole"));
    cache.flush();
    let swapped = folder.path().join(numbered(2).name().to_string());
    std::fs::rename(file().unwrap(), swapped).unwrap();
    assert!(
        cache.get(&numbered(2)).await.is_empty(),
        "an answer for another address"
    );
}
