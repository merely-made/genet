use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[cfg(all(feature = "redb", not(target_arch = "wasm32")))]
mod kept;

const HERE: &str = "https://example.test";
const FRAME: &str = "https://example.test^top=https://other.test";

fn u(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn s(text: Option<Text>) -> Option<String> {
    text.map(|text| String::from_utf16_lossy(&text))
}

type News = (Kind, Option<String>, Option<String>, Option<String>);

struct Page {
    areas: Areas,
    id: DocumentId,
    window: WindowId,
}

impl Page {
    fn new(storage: &PageStorage, key: &str) -> Self {
        Self::within(storage, key, WindowId::next())
    }

    fn within(storage: &PageStorage, key: &str, window: WindowId) -> Self {
        let areas = storage.areas().clone();
        let id = areas.enter(key, window, None);
        Self { areas, id, window }
    }

    fn set(&self, kind: Kind, name: &str, value: &str) {
        let done = self
            .areas
            .set(self.id, kind, &u(name), &u(value), "https://example.test/a");
        done.expect("there is room");
    }

    fn get(&self, kind: Kind, name: &str) -> Option<String> {
        s(self.areas.get(self.id, kind, &u(name)))
    }

    fn news(&self) -> Vec<News> {
        let news = self.areas.news(self.id).into_iter();
        news.map(|news| (news.kind, s(news.name), s(news.old), s(news.new)))
            .collect()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.areas.leave(self.id);
    }
}

#[test]
fn an_area_is_a_map_that_counts_its_characters() {
    let page = Page::new(&PageStorage::default(), HERE);
    for kind in [Kind::Local, Kind::Session] {
        assert_eq!(page.get(kind, "a"), None);
        page.set(kind, "a", "1");
        page.set(kind, "b", "22");
        page.set(kind, "", "");
        assert_eq!(page.get(kind, "b").as_deref(), Some("22"));
        assert_eq!(page.get(kind, "").as_deref(), Some(""));
        assert_eq!(page.areas.len(page.id, kind), 3);
        assert_eq!(s(page.areas.name(page.id, kind, 1)).as_deref(), Some("b"));
        assert_eq!(page.areas.name(page.id, kind, 3), None);
        page.areas.remove(page.id, kind, &u("a"), "");
        page.areas.remove(page.id, kind, &u("a"), "");
        assert_eq!(page.areas.names(page.id, kind).len(), 2);
        page.areas.clear(page.id, kind, "");
        assert_eq!(page.areas.len(page.id, kind), 0);
    }
}

#[test]
fn a_lone_surrogate_stays_one() {
    let page = Page::new(&PageStorage::default(), HERE);
    let odd = [0xD800, 0x61, 0xDC00];
    let done = page.areas.set(page.id, Kind::Local, &odd, &odd, "");
    assert_eq!(done, Ok(()));
    assert_eq!(
        page.areas.get(page.id, Kind::Local, &odd).as_deref(),
        Some(&odd[..])
    );
}

#[test]
fn a_full_area_refuses_and_keeps_what_it_has() {
    let storage = PageStorage::in_memory(Limits {
        local: 10,
        session: 4,
        ..Limits::default()
    });
    let page = Page::new(&storage, HERE);
    page.set(Kind::Local, "name", "123456");
    let refused = page
        .areas
        .set(page.id, Kind::Local, &u("name"), &u("1234567"), "");
    assert_eq!(
        refused,
        Err(Full {
            limit: 10,
            needed: 11
        })
    );
    assert_eq!(page.get(Kind::Local, "name").as_deref(), Some("123456"));
    page.set(Kind::Local, "name", "12");
    page.set(Kind::Local, "more", "");
    assert!(
        page.areas
            .set(page.id, Kind::Session, &u("name"), &u("1"), "")
            .is_err()
    );
}

#[test]
fn sites_and_partitions_see_only_their_own() {
    let storage = PageStorage::default();
    let (page, frame) = (Page::new(&storage, HERE), Page::new(&storage, FRAME));
    page.set(Kind::Local, "a", "page");
    assert_eq!(frame.get(Kind::Local, "a"), None);
    frame.set(Kind::Local, "a", "frame");
    assert_eq!(page.get(Kind::Local, "a").as_deref(), Some("page"));
    assert_eq!(page.news(), []);
    assert_eq!(frame.news(), []);
}

#[test]
fn the_others_hear_of_a_change_and_the_writer_does_not() {
    let storage = PageStorage::default();
    let writer = Page::new(&storage, HERE);
    let beside = Page::within(&storage, HERE, writer.window);
    let elsewhere = Page::new(&storage, HERE);
    let some = |text: &str| Some(text.to_owned());

    writer.set(Kind::Local, "a", "1");
    writer.set(Kind::Local, "a", "1");
    writer.set(Kind::Local, "a", "2");
    writer.areas.remove(writer.id, Kind::Local, &u("a"), "");
    writer.areas.remove(writer.id, Kind::Local, &u("a"), "");
    writer.areas.clear(writer.id, Kind::Local, "");
    let told = vec![
        (Kind::Local, some("a"), None, some("1")),
        (Kind::Local, some("a"), some("1"), some("2")),
        (Kind::Local, some("a"), some("2"), None),
    ];
    assert_eq!(beside.news(), told);
    assert_eq!(elsewhere.news(), told);
    assert_eq!(beside.news(), []);

    writer.set(Kind::Session, "a", "1");
    writer.areas.clear(writer.id, Kind::Session, "");
    let told = vec![
        (Kind::Session, some("a"), None, some("1")),
        (Kind::Session, None, None, None),
    ];
    assert_eq!(beside.news(), told);
    assert_eq!(elsewhere.news(), []);
    assert_eq!(writer.news(), []);
}

#[test]
fn a_page_is_woken_once_until_it_takes_its_news() {
    let storage = PageStorage::default();
    let writer = Page::new(&storage, HERE);
    let count = Arc::new(AtomicUsize::new(0));
    let counted = count.clone();
    let areas = storage.areas().clone();
    let wake: Wake = Arc::new(move || {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    let listener = areas.enter(HERE, WindowId::next(), Some(wake));
    writer.set(Kind::Local, "a", "1");
    writer.set(Kind::Local, "a", "2");
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert!(areas.has_news(listener));
    assert_eq!(areas.news(listener).len(), 2);
    assert!(!areas.has_news(listener));
    writer.set(Kind::Local, "a", "3");
    assert_eq!(count.load(Ordering::Relaxed), 2);
}

#[test]
fn a_page_that_never_takes_its_news_keeps_the_newest() {
    let storage = PageStorage::default();
    let (writer, sleeper) = (Page::new(&storage, HERE), Page::new(&storage, HERE));
    for number in 0..5000 {
        writer.set(Kind::Local, "a", &number.to_string());
    }
    let news = sleeper.news();
    assert_eq!(news.len(), 4096);
    assert_eq!(news.last().and_then(|news| news.3.as_deref()), Some("4999"));
}

#[test]
fn a_session_area_lives_as_long_as_its_window() {
    let storage = PageStorage::default();
    let first = Page::new(&storage, HERE);
    first.set(Kind::Session, "a", "1");
    let window = first.window;
    drop(first);
    let next = Page::within(&storage, HERE, window);
    assert_eq!(next.get(Kind::Session, "a").as_deref(), Some("1"));

    let opened = WindowId::next();
    storage.areas().copy_window(window, opened);
    let child = Page::within(&storage, HERE, opened);
    child.set(Kind::Session, "a", "2");
    assert_eq!(next.get(Kind::Session, "a").as_deref(), Some("1"));

    storage.areas().close_window(window);
    assert_eq!(next.get(Kind::Session, "a"), None);
    assert_eq!(child.get(Kind::Session, "a").as_deref(), Some("2"));
}

#[test]
fn a_storage_key_says_whose_it_is() {
    let read = |key| {
        let key = StorageKey::read(key);
        (key.origin.to_owned(), key.inside.map(str::to_owned))
    };
    assert_eq!(read(HERE), (HERE.to_owned(), None));
    assert_eq!(read("https://example.test^cross"), (HERE.to_owned(), None));
    assert_eq!(
        read(FRAME),
        (HERE.to_owned(), Some("https://other.test".to_owned()))
    );
    let passing = format!("{HERE}^top=opaque:3.1{}", genet_idb::TRANSIENT_MARK);
    assert_eq!(
        read(&passing),
        (HERE.to_owned(), Some("opaque:3.1".to_owned()))
    );
}

#[test]
fn changes_are_counted_and_looking_is_no_change() {
    let storage = PageStorage::default();
    let page = Page::new(&storage, HERE);
    assert_eq!(storage.changes(), 0);
    page.set(Kind::Local, "a", "1");
    let changed = storage.changes();
    assert!(changed > 0);
    page.set(Kind::Local, "a", "1");
    page.set(Kind::Session, "a", "1");
    assert_eq!(page.get(Kind::Local, "a").as_deref(), Some("1"));
    assert_eq!(storage.held().unwrap().len(), 1);
    assert_eq!(storage.changes(), changed);
    storage.forget(|_| true).unwrap();
    assert!(storage.changes() > changed);
}

#[test]
fn forgetting_a_site_empties_its_areas_and_tells_its_pages() {
    let storage = PageStorage::default();
    let (page, frame) = (Page::new(&storage, HERE), Page::new(&storage, FRAME));
    let other = Page::new(&storage, "https://other.test");
    for page in [&page, &frame, &other] {
        page.set(Kind::Local, "a", "1");
        page.set(Kind::Session, "a", "1");
    }
    storage.forget(|key| key.origin == HERE).unwrap();
    for kind in [Kind::Local, Kind::Session] {
        assert_eq!(page.get(kind, "a"), None);
        assert_eq!(frame.get(kind, "a"), None);
        assert_eq!(other.get(kind, "a").as_deref(), Some("1"));
    }
    let told = vec![
        (Kind::Local, None, None, None),
        (Kind::Session, None, None, None),
    ];
    assert_eq!(page.news(), told);
    assert_eq!(frame.news(), told);
    assert_eq!(other.news(), []);
    let left: Vec<_> = storage.held().unwrap().into_keys().collect();
    assert_eq!(left, ["https://other.test".into()]);
}

#[test]
fn pages_in_several_threads_share_one_storage() {
    let storage = PageStorage::default();
    let seen = Mutex::new(0);
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let (storage, seen) = (&storage, &seen);
            scope.spawn(move || {
                let page = Page::new(storage, HERE);
                for number in 0..1000 {
                    page.set(Kind::Local, &format!("{thread}-{number}"), "x");
                }
                *seen.lock().unwrap() += 1;
            });
        }
    });
    assert_eq!(*seen.lock().unwrap(), 4);
    let page = Page::new(&storage, HERE);
    assert_eq!(page.areas.len(page.id, Kind::Local), 4000);
}
