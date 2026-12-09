use super::*;

fn doc(url: &str, serial: u64) -> Document {
    Document { origin: Origin::of_url(url, serial), url: url.to_owned() }
}

fn policy(files: FileStorage) -> Policy {
    Policy { partitioning: StoragePartitioning::ByTopLevelSite, files, nonce: 7 }
}

#[test]
fn local_files_share_a_key_split_by_file_or_get_none() {
    let page = [doc("file:///C:/pages/a.html?x#y", 1)];
    assert_eq!(key(&page, &policy(FileStorage::Shared)).as_deref(), Some("file://"));
    assert_eq!(
        key(&page, &policy(FileStorage::PerFile)).as_deref(),
        Some("file:///C:/pages/a.html")
    );
    assert_eq!(key(&page, &policy(FileStorage::Refused)), None);
    // Any other opaque origin stays refused.
    assert_eq!(key(&[doc("data:text/html,x", 2)], &policy(FileStorage::Shared)), None);
}

#[test]
fn a_blank_frame_of_a_local_file_shares_its_key() {
    let chain = minted(vec![doc("about:blank", 1), doc("file:///C:/a.html", 1)]);
    assert_eq!(key(&chain, &policy(FileStorage::Shared)).as_deref(), Some("file://"));
    // A blank frame with an opaque origin of its own is still refused.
    let chain = minted(vec![doc("about:blank", 2), doc("file:///C:/a.html", 1)]);
    assert_eq!(key(&chain, &policy(FileStorage::Shared)), None);
}

#[test]
fn a_frame_under_an_opaque_top_gets_a_partition_of_its_own_in_memory() {
    let under = |serial| [doc("https://a.test/f", 9), doc("data:text/html,top", serial)];
    let one = key(&under(3), &policy(FileStorage::Shared)).unwrap();
    let two = key(&under(4), &policy(FileStorage::Shared)).unwrap();
    assert_ne!(one, two);
    assert_eq!(one, format!("https://a.test^top=opaque:7.3{}", genet_idb::TRANSIENT_MARK));
    // Unpartitioned, it is keyed by origin alone, as everywhere else.
    let by_origin = Policy { partitioning: StoragePartitioning::ByOrigin, ..policy(FileStorage::Shared) };
    assert_eq!(key(&under(3), &by_origin).as_deref(), Some("https://a.test"));
}

#[test]
fn local_files_partition_like_one_site() {
    let files = policy(FileStorage::PerFile);
    let chain = [doc("file:///C:/b.html", 1), doc("file:///C:/a.html", 2)];
    assert_eq!(key(&chain, &files).as_deref(), Some("file:///C:/b.html"));
    let web_in_file = [doc("https://a.test/", 1), doc("file:///C:/a.html", 2)];
    assert_eq!(key(&web_in_file, &files).as_deref(), Some("https://a.test^top=file://"));
}
