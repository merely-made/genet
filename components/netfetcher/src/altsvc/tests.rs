use super::*;

fn page(url: &str) -> Url {
    Url::parse(url).unwrap()
}

fn answer(value: &str) -> Vec<(String, String)> {
    vec![("Alt-Svc".to_owned(), value.to_owned())]
}

fn offered(value: &str) -> Option<H3Offer> {
    parse_alt_svc(value, SystemTime::UNIX_EPOCH, None)
}

fn lasting(value: &str) -> Option<u64> {
    let until = offered(value)?.until;
    Some(
        until
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
}

#[test]
fn an_offer_lasts_as_long_as_the_site_states_or_a_day() {
    assert_eq!(lasting("h3=\":443\"; ma=3600"), Some(3600));
    assert_eq!(lasting("h3=\":443\""), Some(24 * 60 * 60));
    assert_eq!(lasting("h3=\":443\"; ma=0"), None);
    let aged = parse_alt_svc("h3=\":443\"; ma=100", SystemTime::UNIX_EPOCH, Some("40"));
    assert_eq!(
        aged.unwrap().until,
        SystemTime::UNIX_EPOCH + Duration::from_secs(60)
    );
}

#[test]
fn an_offer_keeps_its_host_its_port_and_whether_it_outlives_the_network() {
    let offer = offered("h2=\":443\", h3=\"Alt.Example:8443\"; ma=60; persist=1").unwrap();
    assert_eq!(offer.host.as_deref(), Some("alt.example"));
    assert_eq!(offer.port, 8443);
    assert!(offer.persist);
    let plain = offered("h3=\":443\"").unwrap();
    assert_eq!((plain.host, plain.persist), (None, false));
    assert_eq!(offered("h2=\":443\""), None);
    assert_eq!(offered("clear"), None);
}

#[test]
fn an_offer_belongs_to_one_origin_and_one_visited_site() {
    let store = InMemoryAltSvc::new();
    let url = page("https://cdn.example/a.png");
    note_offers(
        &store,
        "https://news.example",
        &url,
        &answer("h3=\":8443\""),
    );
    let route = store.route("https://news.example", &url).unwrap();
    assert_eq!((route.host.as_str(), route.port), ("cdn.example", 8443));
    assert_eq!(store.route("https://shop.example", &url), None);
    let other_port = page("https://cdn.example:444/a.png");
    assert_eq!(store.route("https://news.example", &other_port), None);
    let clear = page("http://cdn.example/a.png");
    assert_eq!(store.route("https://news.example", &clear), None);
}

#[test]
fn a_new_statement_replaces_the_old_one() {
    let store = InMemoryAltSvc::new();
    let url = page("https://a.example/");
    note_offers(&store, "", &url, &answer("h3=\":443\""));
    note_offers(&store, "", &url, &[]);
    assert!(store.route("", &url).is_some());
    note_offers(&store, "", &url, &answer("h2=\":443\""));
    assert!(store.route("", &url).is_none());
    note_offers(&store, "", &url, &answer("h3=\":443\""));
    note_offers(&store, "", &url, &answer("clear"));
    assert!(store.route("", &url).is_none());
}

#[test]
fn a_network_change_drops_offers_that_do_not_ask_to_stay() {
    let store = InMemoryAltSvc::new();
    let (leaves, stays) = (page("https://a.example/"), page("https://b.example/"));
    note_offers(&store, "", &leaves, &answer("h3=\":443\""));
    note_offers(&store, "", &stays, &answer("h3=\":443\"; persist=1"));
    store.network_changed();
    assert!(store.route("", &leaves).is_none());
    assert!(store.route("", &stays).is_some());
}

#[test]
fn a_forgotten_site_takes_its_offers_and_those_made_on_its_pages() {
    let store = InMemoryAltSvc::new();
    let cdn = page("https://cdn.example/a.png");
    let news = page("https://img.news.example/logo");
    for site in ["https://news.example", "https://shop.example"] {
        note_offers(&store, site, &cdn, &answer("h3=\":443\""));
        note_offers(&store, site, &news, &answer("h3=\":443\""));
    }
    store.forget_site("News.example");
    assert!(store.route("https://news.example", &cdn).is_none());
    assert!(store.route("https://shop.example", &news).is_none());
    assert!(store.route("https://shop.example", &cdn).is_some());
}

#[test]
fn saved_offers_return_after_a_restart_and_leave_when_cleared() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("profile").join("offers");
    let url = page("https://a.example/");
    let gone = page("https://gone.example/");
    {
        let store = SavedAltSvc::open(&file);
        note_offers(&store, "", &url, &answer("h3=\":443\"; ma=600"));
        store.record(
            offerer("", &gone),
            H3Offer {
                host: None,
                port: 443,
                until: SystemTime::UNIX_EPOCH,
                persist: true,
            },
        );
        store.save().unwrap();
    }
    let store = SavedAltSvc::open(&file);
    assert!(store.route("", &url).is_some());
    assert_eq!(store.offers.offers.lock().unwrap().len(), 1);
    store.clear();
    store.save().unwrap();
    assert!(SavedAltSvc::open(&file).route("", &url).is_none());
    std::fs::write(&file, b"GNAS\x02\x00anything").unwrap();
    assert!(SavedAltSvc::open(&file).route("", &url).is_none());
}
