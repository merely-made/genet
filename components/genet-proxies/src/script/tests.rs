use std::net::{IpAddr, Ipv4Addr};
use std::sync::Mutex as StdMutex;

use genet_wire::TransportFuture;
use genet_wire::network::ProxyKind;

use super::boa::{Given, Script};
use super::clock::{Clock, Moment, dates, hours, weekdays};
use super::helpers::{self, Names};
use super::*;
use crate::FixedProxies;

struct Book;

impl NameFinder for Book {
    fn addresses<'a>(&'a self, host: &'a str) -> Finding<'a, Result<Vec<IpAddr>, WireError>> {
        Box::pin(async move {
            match host {
                "tree.example" => Ok(vec![
                    "2001:db8::7".parse().unwrap(),
                    Ipv4Addr::new(192, 0, 2, 7).into(),
                ]),
                _ => Err(WireError::NoAddress(host.to_owned())),
            }
        })
    }
}

#[derive(Default)]
struct Shelf {
    answers: StdMutex<Vec<(u16, &'static str, &'static str)>>,
    asked: StdMutex<Vec<String>>,
}

impl Shelf {
    fn with(answers: &[(u16, &'static str, &'static str)]) -> Arc<Self> {
        Arc::new(Self {
            answers: StdMutex::new(answers.iter().rev().copied().collect()),
            asked: StdMutex::default(),
        })
    }
}

impl Transport for Shelf {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        self.asked.lock().unwrap().push(request.url.into());
        let answer = self.answers.lock().unwrap().pop();
        Box::pin(std::future::ready(match answer {
            Some((status, location, text)) => {
                let headers = vec![("Location".to_owned(), location.to_owned())];
                Ok(RawResponse::once(status, headers, text.into()))
            },
            None => Err(WireError::Refused),
        }))
    }
}

fn at(url: &str) -> Url {
    Url::parse(url).unwrap()
}

fn over(shelf: &Arc<Shelf>, otherwise: Option<Arc<dyn ProxyFinder>>) -> ScriptProxies {
    let address = at("http://proxy.example/pac");
    ScriptProxies::over(address, shelf.clone(), Some(Arc::new(Book)), otherwise)
}

async fn run(text: &str, url: &str) -> Result<String, String> {
    let text = text.to_owned();
    let url = at(url);
    let runner = Runner::start(text, Some(Arc::new(Book))).await?;
    runner.find(shown(&url), url.host_str().unwrap()).await
}

#[tokio::test]
async fn a_script_from_a_server_decides_for_each_address() {
    let text = r#"
        function FindProxyForURL(url, host) {
            if (isPlainHostName(host) || dnsDomainIs(host, ".near.example")) return "DIRECT";
            if (shExpMatch(url, "https:*")) return "SOCKS5 socks.example; PROXY proxy.example:3128";
            return null;
        }"#;
    let shelf = Shelf::with(&[(302, "/moved/proxy.pac", ""), (200, "", text)]);
    let proxies = over(&shelf, None);
    let hops = proxies
        .hops(&at("https://tree.example/leaf"))
        .await
        .unwrap();
    let kinds: Vec<_> = hops
        .iter()
        .map(|hop| match hop {
            Hop::Direct => None,
            Hop::Proxy(proxy) => Some((proxy.kind, proxy.port)),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            Some((ProxyKind::Socks5, 1080)),
            Some((ProxyKind::Http, 3128))
        ]
    );
    for url in [
        "https://printer/",
        "https://www.near.example/",
        "http://tree.example/",
    ] {
        assert_eq!(proxies.hops(&at(url)).await, Ok(vec![Hop::Direct]), "{url}");
    }
    let asked = shelf.asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [
            "http://proxy.example/pac",
            "http://proxy.example/moved/proxy.pac"
        ]
    );
}

#[tokio::test]
async fn a_secure_address_is_shown_without_its_path() {
    let text = "function FindProxyForURL(url, host) { return url + ' ' + host; }";
    for (url, seen) in [
        (
            "https://mark:secret@tree.example:8443/a?b#c",
            "https://tree.example:8443/ tree.example",
        ),
        ("wss://tree.example/a", "wss://tree.example/ tree.example"),
        (
            "http://mark:secret@tree.example/a?b#c",
            "http://tree.example/a?b tree.example",
        ),
        ("http://[2001:db8::7]/", "http://[2001:db8::7]/ 2001:db8::7"),
    ] {
        assert_eq!(run(text, url).await.unwrap(), seen);
    }
}

#[tokio::test]
async fn the_helpers_do_what_scripts_expect() {
    for (call, expected) in [
        ("isResolvable(host)", "true"),
        ("isResolvable('nobody.example')", "false"),
        ("dnsResolve(host)", "192.0.2.7"),
        ("dnsResolve('nobody.example')", "null"),
        ("dnsResolveEx(host)", "2001:db8::7;192.0.2.7"),
        ("isInNet(host, '192.0.2.0', '255.255.255.0')", "true"),
        ("isInNet(host, '192.0.3.0', '255.255.255.0')", "false"),
        (
            "isInNet('198.51.100.4', '198.51.100.4', '255.255.255.255')",
            "true",
        ),
        ("isInNet('nobody.example', '0.0.0.0', '0.0.0.0')", "false"),
        ("isInNetEx(host, '2001:db8::/32')", "true"),
        ("isInNetEx('198.51.100.4', '10.0.0.0/8')", "false"),
        ("localHostOrDomainIs('tree', host)", "true"),
        ("localHostOrDomainIs('tree.bush.example', host)", "false"),
        ("dnsDomainLevels(host)", "1"),
        ("convert_addr('192.0.2.1') == 3221225985", "true"),
        (
            "sortIpAddressList('10.0.0.2;2001:db8::1;10.0.0.1')",
            "2001:db8::1;10.0.0.1;10.0.0.2",
        ),
        ("/^\\d+\\.\\d+\\.\\d+\\.\\d+$/.test(myIpAddress())", "true"),
        (
            "weekdayRange('SUN', 'SAT') && timeRange(0, 23) && dateRange('JAN', 'DEC')",
            "true",
        ),
        ("weekdayRange('MON', 'SUN', 'GMT')", "true"),
        ("typeof alert('seen')", "object"),
    ] {
        let text = format!("function FindProxyForURL(url, host) {{ return String({call}); }}");
        assert_eq!(
            run(&text, "http://tree.example/").await.as_deref(),
            Ok(expected),
            "{call}"
        );
    }
}

#[tokio::test]
async fn a_script_with_a_mistake_says_what_it_is() {
    for (text, fault) in [
        ("function FindProxyForURL(url host) {}", "SyntaxError"),
        ("var proxy = 'DIRECT';", "no function FindProxyForURL"),
        ("function FindProxyForURL() { return missing; }", "missing"),
        (
            "function FindProxyForURL() { while (true) {} }",
            "iteration loops",
        ),
        (
            "function FindProxyForURL() { return FindProxyForURL(); }",
            "recursive calls",
        ),
        (
            "function FindProxyForURL() { return timeRange('noon'); }",
            "timeRange takes",
        ),
    ] {
        let why = run(text, "http://tree.example/").await.unwrap_err();
        assert!(why.contains(fault) && !why.contains('\n'), "{why}");
    }
    let shelf = Shelf::with(&[(
        200,
        "",
        "function FindProxyForURL() { return 'PROXI a:1'; }",
    )]);
    let why = over(&shelf, None).hops(&at("http://tree.example/")).await;
    let expected = r#"its answer "PROXI a:1" names no proxy"#;
    assert_eq!(why, Err(WireError::ProxyScript(expected.to_owned())));
}

#[tokio::test]
async fn a_script_that_cannot_be_had_refuses_or_leaves_the_choice_to_another() {
    let url = at("http://tree.example/");
    let shelf = Shelf::with(&[(404, "", "")]);
    let strict = over(&shelf, None);
    for _ in 0..2 {
        let expected = WireError::ProxyScript("proxy.example answers 404".to_owned());
        assert_eq!(strict.hops(&url).await, Err(expected));
    }
    assert_eq!(
        shelf.asked.lock().unwrap().len(),
        1,
        "a failure rests for a while"
    );
    let helped = over(&Shelf::with(&[]), Some(Arc::new(FixedProxies::default())));
    assert_eq!(helped.hops(&url).await, Ok(vec![Hop::Direct]));
}

#[tokio::test]
async fn a_script_is_read_again_in_the_background() {
    let first = "function FindProxyForURL() { return 'PROXY one:1'; }";
    let second = "function FindProxyForURL() { return 'PROXY two:2'; }";
    let shelf = Shelf::with(&[(200, "", first), (200, "", second)]);
    let proxies = over(&shelf, None);
    let url = at("http://tree.example/");
    let named = |hops: Result<Vec<Hop>, WireError>| match &hops.unwrap()[..] {
        [Hop::Proxy(proxy)] => proxy.host.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(named(proxies.hops(&url).await), "one");
    for expected in ["two", "two"] {
        proxies.0.held.lock().await.tried = None;
        assert!(!named(proxies.hops(&url).await).is_empty());
        for _ in 0..200 {
            if !proxies.0.held.lock().await.is_reading {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(named(proxies.hops(&url).await), expected);
    }
    assert_eq!(
        shelf.asked.lock().unwrap().len(),
        3,
        "a failed read keeps the script"
    );
}

#[tokio::test]
async fn a_script_may_lie_in_a_file() {
    let folder = std::env::temp_dir().join(format!("genet-proxies-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("proxy.pac");
    let text = "\u{feff}function FindProxyForURL() { return 'SOCKS proxy.example'; }";
    std::fs::write(&file, text).unwrap();
    let address = Url::from_file_path(&file).unwrap();
    let proxies = ScriptProxies::new(address, None, None).unwrap();
    let hops = proxies.hops(&at("http://tree.example/")).await.unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(matches!(&hops[..], [Hop::Proxy(proxy)] if proxy.kind == ProxyKind::Socks4));
}

#[tokio::test]
async fn a_script_keeps_its_variables_between_questions() {
    let names = Names::new(None, tokio::runtime::Handle::current());
    let text = "var asked = 0; function FindProxyForURL() { return String(++asked); }";
    let mut script = Script::new(text, names).unwrap();
    for expected in ["1", "2", "3"] {
        assert_eq!(
            script.find("http://tree.example/", "tree.example").unwrap(),
            expected
        );
    }
}

fn clock() -> Clock {
    let here = Moment {
        weekday: 3,
        day: 24,
        month: 11,
        year: 2025,
        hour: 23,
        minute: 30,
        second: 15,
    };
    let greenwich = Moment {
        weekday: 4,
        day: 25,
        hour: 4,
        ..here
    };
    Clock::of(here, greenwich)
}

fn given(text: &str) -> Vec<Given> {
    let words = text.split_whitespace();
    let read = words.map(|word| match word.parse() {
        Ok(number) => Given::Number(number),
        Err(_) => Given::Text(word.to_owned()),
    });
    read.collect()
}

#[test]
fn weekdays_wrap_round_the_weekend() {
    for (days, expected) in [
        ("WED", true),
        ("THU", false),
        ("THU GMT", true),
        ("MON FRI", true),
        ("sat wed", true),
        ("FRI TUE", false),
    ] {
        assert_eq!(weekdays(&given(days), &clock()), Ok(expected), "{days}");
    }
    for days in ["", "FUNDAY", "MON TUE WED", "3"] {
        assert!(weekdays(&given(days), &clock()).is_err(), "{days}");
    }
}

#[test]
fn dates_compare_the_parts_that_are_named() {
    for (from_to, expected) in [
        ("24", true),
        ("25", false),
        ("25 GMT", true),
        ("DEC", true),
        ("2025", true),
        ("20 26", true),
        ("26 20", false),
        ("NOV JAN", true),
        ("JAN NOV", false),
        ("2024 2026", true),
        ("20 DEC 6 JAN", true),
        ("DEC 2025 JAN 2026", true),
        ("25 DEC 2025 6 JAN 2026", false),
        ("24 DEC 2025 24 DEC 2025", true),
    ] {
        assert_eq!(dates(&given(from_to), &clock()), Ok(expected), "{from_to}");
    }
    for from_to in ["", "DEC 5", "1 2 3", "1 2 3 4", "SOON"] {
        assert!(dates(&given(from_to), &clock()).is_err(), "{from_to}");
    }
}

#[test]
fn hours_minutes_and_seconds_include_both_ends() {
    for (from_to, expected) in [
        ("23", true),
        ("4 GMT", true),
        ("9 17", false),
        ("22 6", true),
        ("23 30 23 30", true),
        ("23 31 23 45", false),
        ("23 30 15 23 30 16", true),
        ("23 30 16 23 30 20", false),
    ] {
        assert_eq!(hours(&given(from_to), &clock()), Ok(expected), "{from_to}");
    }
    for from_to in ["", "1 2 3", "noon", "9.5 17"] {
        assert!(hours(&given(from_to), &clock()).is_err(), "{from_to}");
    }
}

#[test]
fn an_address_list_is_sorted_or_refused() {
    assert_eq!(helpers::sorted("10.0.0.2; ::1"), "::1;10.0.0.2");
    assert_eq!(helpers::sorted("10.0.0.2;tree"), "");
}
