use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::{Exceptions, read_proxy};

fn used(proxies: &FixedProxies, url: &str) -> String {
    match proxies.hop(&Url::parse(url).unwrap()) {
        Hop::Direct => "direct".to_owned(),
        Hop::Proxy(proxy) => format!("{:?} {proxy}", proxy.kind),
    }
}

#[test]
fn a_windows_list_names_one_server_or_one_for_each_kind() {
    let one = server_list::read("proxy.example:8080", "*.near.example;<local>");
    assert_eq!(
        used(&one, "http://tree.example/"),
        "Http proxy.example:8080"
    );
    assert_eq!(
        used(&one, "https://tree.example/"),
        "Http proxy.example:8080"
    );
    assert_eq!(used(&one, "https://www.near.example/"), "direct");
    assert_eq!(
        used(&one, "https://near.example/"),
        "Http proxy.example:8080"
    );
    assert_eq!(used(&one, "http://printer/"), "direct");
    let each = server_list::read("http=plain:1;https=secure:2;ftp=files:3;socks=other:4", "");
    assert_eq!(used(&each, "http://tree.example/"), "Http plain:1");
    assert_eq!(used(&each, "https://tree.example/"), "Http secure:2");
    assert_eq!(used(&each, "wss://tree.example/"), "Socks4 other:4");
    let written = server_list::read("socks=socks5://other:4 http=https://plain", "");
    assert_eq!(used(&written, "https://tree.example/"), "Socks5 other:4");
    assert_eq!(used(&written, "http://tree.example/"), "Https plain:443");
    assert!(server_list::read(" ; ", "").is_empty());
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn environment_variables_name_proxies_in_small_or_capital_letters() {
    let read = |set: &'static [(&str, &str)]| {
        platform::from_environment(&move |name: &str| {
            let found = set.iter().find(|(held, _)| *held == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    };
    let some = read(&[
        ("http_proxy", "proxy.example:3128"),
        ("HTTP_PROXY", "other.example:1"),
        ("HTTPS_PROXY", "socks5h://mark:secret@proxy.example"),
        ("https_proxy", " "),
        ("NO_PROXY", "near.example,10.0.0.0/8"),
    ])
    .unwrap();
    assert_eq!(
        used(&some, "http://tree.example/"),
        "Http proxy.example:3128"
    );
    assert_eq!(
        used(&some, "https://tree.example/"),
        "Socks5 proxy.example:1080"
    );
    assert_eq!(used(&some, "https://www.near.example/"), "direct");
    assert_eq!(some.secure.unwrap().login.unwrap().user, "mark");
    assert_eq!(read(&[("no_proxy", "*")]), None);
    assert_eq!(read(&[("http_proxy", "ftp://what")]), None);
}

#[tokio::test]
async fn the_settings_are_read_again_every_few_seconds() {
    let times = Arc::new(AtomicUsize::new(0));
    let count = times.clone();
    let proxies = SystemProxies::reading(None, move || {
        count.fetch_add(1, Ordering::SeqCst);
        let proxy = read_proxy("proxy.example").unwrap();
        SystemSettings::Fixed(FixedProxies::for_all(proxy, Exceptions::default()))
    });
    let url = Url::parse("http://tree.example/").unwrap();
    let first = proxies.finder();
    assert!(matches!(
        proxies.hops(&url).await.unwrap()[..],
        [Hop::Proxy(_)]
    ));
    assert_eq!(times.load(Ordering::SeqCst), 1);
    if let Some(held) = proxies.held.lock().unwrap().as_mut() {
        held.read -= READ_AGAIN;
    }
    assert!(Arc::ptr_eq(&first, &proxies.finder()), "nothing changed");
    assert_eq!(times.load(Ordering::SeqCst), 2);
}

#[test]
fn this_computers_own_settings_can_be_read() {
    let settings = SystemSettings::now();
    assert_eq!(settings, SystemSettings::now());
}

#[cfg(all(unix, not(target_os = "macos")))]
struct Portal(Arc<Mutex<Vec<String>>>);

#[cfg(all(unix, not(target_os = "macos")))]
#[zbus::interface(name = "org.freedesktop.portal.ProxyResolver")]
impl Portal {
    fn lookup(&self, uri: String) -> zbus::fdo::Result<Vec<String>> {
        let answer = match uri.as_str() {
            "https://tree.example/" => &["http://proxy.example:3128", "novel://a", "direct://"][..],
            "http://[2001:db8::7]:81/" => &["socks5://proxy.example"][..],
            "http://bad.example/" => &[][..],
            _ => &["direct://"][..],
        };
        self.0.lock().unwrap().push(uri);
        match answer {
            [] => Err(zbus::fdo::Error::Failed("no".to_owned())),
            answer => Ok(answer.iter().map(ToString::to_string).collect()),
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
#[ignore = "needs a session bus of its own: dbus-run-session -- cargo test -p genet-proxies -- --ignored"]
#[tokio::test]
async fn the_desktop_is_asked_for_each_site() {
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let bus = zbus::connection::Builder::session()
        .and_then(|bus| bus.name("org.freedesktop.portal.Desktop"))
        .and_then(|bus| bus.serve_at("/org/freedesktop/portal/desktop", Portal(asked.clone())))
        .unwrap()
        .build()
        .await
        .unwrap();
    let proxies = SystemProxies::reading(None, || SystemSettings::Desktop);
    for (url, expected) in [
        (
            "https://mark:secret@tree.example/leaf?a",
            vec!["proxy.example:3128", "direct"],
        ),
        (
            "wss://tree.example/talk",
            vec!["proxy.example:3128", "direct"],
        ),
        ("http://[2001:db8::7]:81/leaf", vec!["proxy.example:1080"]),
        ("http://near.example/", vec!["direct"]),
        ("http://bad.example/", vec!["direct"]),
        ("http://near.example/again", vec!["direct"]),
        ("http://far.example/", vec!["direct"]),
    ] {
        let hops = proxies.hops(&Url::parse(url).unwrap()).await.unwrap();
        let named: Vec<_> = hops
            .iter()
            .map(|hop| match hop {
                Hop::Direct => "direct".to_owned(),
                Hop::Proxy(proxy) => proxy.to_string(),
            })
            .collect();
        assert_eq!(named, expected, "{url}");
    }
    drop(bus);
    assert_eq!(
        *asked.lock().unwrap(),
        [
            "https://tree.example/",
            "http://[2001:db8::7]:81/",
            "http://near.example/",
            "http://bad.example/",
            "http://far.example/",
        ]
    );
}
