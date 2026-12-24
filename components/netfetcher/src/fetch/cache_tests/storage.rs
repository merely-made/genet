use std::io::{Error, ErrorKind, Write as _};

use super::*;
use crate::cache::DiskHttpCache;

#[tokio::test]
async fn a_part_is_cut_from_a_whole_kept_answer() {
    let server = Server::with([lasting(b"0123456789")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("0123456789"));
    let part = fetch(with_header("range", "bytes=2-4"), &cx).await;
    assert_eq!(part.status, 206);
    assert_eq!(
        util::header_val(&part.headers, "content-range"),
        Some("bytes 2-4/10")
    );
    assert_eq!(part.bytes().await.unwrap().as_ref(), b"234");
    assert_eq!(server.times(), 1);
}

#[tokio::test]
async fn a_body_over_the_limit_is_handed_on_and_not_kept() {
    let packed = {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        out.write_all(&[b'a'; 4096]).unwrap();
        out.finish().unwrap()
    };
    assert!(packed.len() < 128);
    let in_two = || Reply {
        body: vec![
            Ok(Bytes::from_static(b"he")),
            Ok(Bytes::from_static(b"llo")),
        ],
        ..lasting(b"")
    };
    let stated = || {
        reply(
            200,
            &[("cache-control", "max-age=300"), ("content-length", "5")],
            b"hello",
        )
    };
    let compressed = || Reply {
        body: vec![Ok(Bytes::from(packed.clone()))],
        ..reply(
            200,
            &[
                ("cache-control", "max-age=300"),
                ("content-encoding", "gzip"),
            ],
            b"",
        )
    };
    let empty = || Reply {
        body: Vec::new(),
        ..lasting(b"")
    };
    let long = "a".repeat(4096);
    for (name, limit, answer, body, is_kept) in [
        ("in two parts", 4, in_two(), "hello", false),
        ("in two parts", 5, in_two(), "hello", true),
        ("of a stated length", 4, stated(), "hello", false),
        ("of a stated length", 5, stated(), "hello", true),
        ("compressed", 128, compressed(), long.as_str(), false),
        ("compressed", 4096, compressed(), long.as_str(), true),
        ("empty", 0, empty(), "", true),
    ] {
        let server = Server::with([answer]);
        let cx = browser(&server).with_cache_max_body_bytes(limit);
        assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new(body), "{name}");
        let again = fetch(from(NEWS, PICTURE), &cx).await;
        assert_eq!(again.is_network_error(), !is_kept, "{name}, limit {limit}");
        if is_kept {
            assert_eq!(again.bytes().await.unwrap().as_ref(), body.as_bytes());
        }
    }
}

#[tokio::test]
async fn a_body_that_breaks_off_or_is_not_read_to_its_end_is_not_kept() {
    let broken = Reply {
        body: vec![
            Ok(Bytes::from_static(b"part")),
            Err(Error::new(ErrorKind::ConnectionReset, "gone")),
        ],
        ..lasting(b"")
    };
    let server = Server::with([broken, lasting(b"unread"), lasting(b"whole")]);
    let cx = browser(&server);
    assert!(fetch(from(NEWS, PICTURE), &cx).await.bytes().await.is_err());
    drop(fetch(from(NEWS, PICTURE), &cx).await);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("whole"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("whole"));
}

#[tokio::test]
async fn after_a_restart_the_disk_answers_and_only_stale_ones_are_asked_about() {
    let folder = tempfile::tempdir().unwrap();
    let open = || DiskHttpCache::open(folder.path(), DiskHttpCache::DEFAULT_LIMIT).unwrap();
    let aging = "https://cdn.example/b.css";
    let before = Server::with([
        lasting(b"picture"),
        reply(
            200,
            &[("cache-control", "max-age=0"), ("etag", "\"v1\"")],
            b"style",
        ),
    ]);
    {
        let cx = browser_with(&before, open());
        assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("picture"));
        assert_eq!(read(&cx, from(NEWS, aging)).await, new("style"));
    }
    let after = Server::with([reply(304, &[], b"")]);
    let cx = browser_with(&after, open());
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("picture"));
    assert_eq!(after.times(), 0);
    assert_eq!(read(&cx, from(NEWS, aging)).await, checked("style"));
    assert_eq!(after.sent(0, "if-none-match").as_deref(), Some("\"v1\""));
    assert_eq!(after.times(), 1);
}

#[tokio::test]
async fn what_may_not_be_kept_never_reaches_the_disk() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::with([
        reply(200, &[("cache-control", "no-store")], b"SECRET body"),
        reply(
            200,
            &[
                ("cache-control", "max-age=300"),
                ("set-cookie", "session=SECRET"),
            ],
            b"open",
        ),
    ]);
    let cache = Arc::new(DiskHttpCache::open(folder.path(), 1 << 20).unwrap());
    let cx = browser_with(&server, cache.clone());
    let private = "https://news.example/account";
    assert_eq!(read(&cx, from(NEWS, private)).await, new("SECRET body"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("open"));
    cache.flush();
    let written: Vec<Vec<u8>> = std::fs::read_dir(folder.path())
        .unwrap()
        .map(|file| std::fs::read(file.unwrap().path()).unwrap())
        .collect();
    let holds = |text: &[u8]| {
        written
            .iter()
            .any(|file| file.windows(text.len()).any(|part| part == text))
    };
    assert!(holds(b"open"), "the other answer is on the disk");
    assert!(!holds(b"SECRET"));
}

#[tokio::test]
async fn an_offered_route_is_used_until_the_network_changes() {
    let offer = |value| reply(200, &[("alt-svc", value)], b"");
    let server = Server::with([
        offer("h3=\":8443\"; ma=60"),
        reply(200, &[], b""),
        reply(200, &[], b""),
        reply(200, &[], b""),
    ]);
    let cx = browser(&server);
    let ask = |page: &str| fetch(from(page, PICTURE), &cx);
    ask(NEWS).await;
    ask(NEWS).await;
    ask(SHOP).await;
    cx.alt_svc.network_changed();
    ask(NEWS).await;
    assert_eq!(server.route(0), None);
    let route = server.route(1).expect("the offered route");
    assert_eq!((route.host.as_str(), route.port), ("cdn.example", 8443));
    assert_eq!(server.route(2), None, "another visited site");
    assert_eq!(server.route(3), None, "another network");
}
