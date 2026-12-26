use std::time::Instant;

use super::*;

fn open(folder: &Path) -> PageStorage {
    PageStorage::open(folder, Limits::default()).expect("the file opens")
}

#[test]
fn a_local_area_outlives_the_program_and_a_session_area_does_not() {
    let folder = tempfile::tempdir().unwrap();
    let odd = [0xD800, 0x20AC];
    {
        let storage = open(folder.path());
        let (page, frame) = (Page::new(&storage, HERE), Page::new(&storage, FRAME));
        page.set(Kind::Local, "a", "1");
        page.set(Kind::Local, "b", "gone");
        page.set(Kind::Local, "\u{20ac}", "caf\u{e9}");
        page.areas
            .set(page.id, Kind::Local, &odd, &odd, "")
            .unwrap();
        page.areas.remove(page.id, Kind::Local, &u("b"), "");
        page.set(Kind::Session, "a", "1");
        frame.set(Kind::Local, "a", "frame");
    }
    let storage = open(folder.path());
    let (page, frame) = (Page::new(&storage, HERE), Page::new(&storage, FRAME));
    assert_eq!(page.get(Kind::Local, "a").as_deref(), Some("1"));
    assert_eq!(page.get(Kind::Local, "b"), None);
    assert_eq!(
        page.get(Kind::Local, "\u{20ac}").as_deref(),
        Some("caf\u{e9}")
    );
    assert_eq!(
        page.areas.get(page.id, Kind::Local, &odd).as_deref(),
        Some(&odd[..])
    );
    assert_eq!(page.areas.len(page.id, Kind::Local), 3);
    assert_eq!(page.areas.len(page.id, Kind::Session), 0);
    assert_eq!(frame.get(Kind::Local, "a").as_deref(), Some("frame"));
}

#[test]
fn clearing_and_writing_again_keeps_only_the_new_items() {
    let folder = tempfile::tempdir().unwrap();
    {
        let storage = open(folder.path());
        let page = Page::new(&storage, HERE);
        page.set(Kind::Local, "old", "1");
        storage.flush();
        page.set(Kind::Local, "older", "1");
        page.areas.clear(page.id, Kind::Local, "");
        page.set(Kind::Local, "new", "1");
    }
    let storage = open(folder.path());
    let page = Page::new(&storage, HERE);
    let names: Vec<_> = page
        .areas
        .names(page.id, Kind::Local)
        .into_iter()
        .map(|n| s(Some(n)))
        .collect();
    assert_eq!(names, [Some("new".to_owned())]);
    let held = storage.held().unwrap()[HERE];
    assert_eq!(held.local, Size { items: 1, units: 4 });
    assert_eq!(held.bytes(), 8);
    assert_eq!(storage.held_by(HERE), Ok(held));
    assert_eq!(storage.held_by(FRAME), Ok(Held::default()));
}

#[test]
fn sizes_and_forgetting_cover_sites_without_an_open_page() {
    let folder = tempfile::tempdir().unwrap();
    {
        let storage = open(folder.path());
        for key in [HERE, FRAME, "https://other.test"] {
            Page::new(&storage, key).set(Kind::Local, "name", "12");
        }
    }
    let storage = open(folder.path());
    let size = Size { items: 1, units: 6 };
    let held: Vec<_> = storage
        .held()
        .unwrap()
        .into_values()
        .map(|held| held.local)
        .collect();
    assert_eq!(held, [size; 3]);
    storage.forget(|key| key.origin == HERE).unwrap();
    assert_eq!(storage.held().unwrap().len(), 1);
    assert_eq!(Page::new(&storage, HERE).get(Kind::Local, "name"), None);
    drop(storage);
    let storage = open(folder.path());
    assert_eq!(storage.held().unwrap().len(), 1);
    assert_eq!(Page::new(&storage, FRAME).get(Kind::Local, "name"), None);
}

#[test]
fn an_area_nobody_reads_is_put_away_once_it_is_saved() {
    let folder = tempfile::tempdir().unwrap();
    let storage = open(folder.path());
    Page::new(&storage, HERE).set(Kind::Local, "a", "1");
    assert_eq!(storage.areas().loaded(), 1);
    storage.flush();
    drop(Page::new(&storage, "https://other.test"));
    assert_eq!(storage.areas().loaded(), 0);
    assert_eq!(
        Page::new(&storage, HERE).get(Kind::Local, "a").as_deref(),
        Some("1")
    );
}

#[test]
fn a_partition_under_a_passing_page_never_reaches_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let key = format!("{HERE}^top=opaque:3.1{}", genet_idb::TRANSIENT_MARK);
    let storage = open(folder.path());
    let page = Page::new(&storage, &key);
    page.set(Kind::Local, "a", "1");
    let beside = Page::new(&storage, &key);
    assert_eq!(beside.get(Kind::Local, "a").as_deref(), Some("1"));
    drop((page, beside));
    assert_eq!(storage.areas().loaded(), 0);
    drop(storage);
    assert!(open(folder.path()).held().unwrap().is_empty());
}

#[test]
fn a_second_program_cannot_open_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let _first = open(folder.path());
    assert!(PageStorage::open(folder.path(), Limits::default()).is_err());
}

#[test]
fn a_damaged_file_is_reported() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(FILE), b"not a database").unwrap();
    assert!(PageStorage::open(folder.path(), Limits::default()).is_err());
}

#[test]
fn many_writes_do_not_wait_for_the_disk() {
    let folder = tempfile::tempdir().unwrap();
    let storage = open(folder.path());
    let page = Page::new(&storage, HERE);
    let begun = Instant::now();
    for number in 0..100_000_u32 {
        page.set(
            Kind::Local,
            &format!("item{}", number % 20_000),
            &number.to_string(),
        );
    }
    let written = begun.elapsed();
    let begun = Instant::now();
    storage.flush();
    println!(
        "100,000 writes: {written:?}, saved in {:?}",
        begun.elapsed()
    );
    assert_eq!(page.areas.len(page.id, Kind::Local), 20_000);
    drop((page, storage));
    let storage = open(folder.path());
    let page = Page::new(&storage, HERE);
    let begun = Instant::now();
    assert_eq!(page.areas.len(page.id, Kind::Local), 20_000);
    println!("20,000 items read in {:?}", begun.elapsed());
}
