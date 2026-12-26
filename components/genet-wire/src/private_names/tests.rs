use std::net::Ipv6Addr;
use std::sync::atomic::{AtomicBool, Ordering};

use hickory_proto::rr::Record;
use hickory_proto::rr::rdata::CNAME;

use super::*;
use crate::TransportFuture;

#[derive(Default)]
struct Service {
    asked: Mutex<Vec<(String, RecordType, usize)>>,
    silent: AtomicBool,
}

impl Transport for Service {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        if self.silent.load(Ordering::SeqCst) {
            lock(&self.asked).push(("silent".into(), RecordType::ANY, 0));
            return Box::pin(async { Err(WireError::Refused) });
        }
        assert_eq!(request.method, http::Method::POST);
        assert_eq!(request.url.as_str(), "https://names.example/dns-query");
        let sent = request.body.unwrap();
        let mut message = Message::from_vec(&sent).unwrap();
        assert_eq!(message.metadata.id, 0);
        assert!(message.metadata.recursion_desired);
        let query = message.queries[0].clone();
        let host = query.name().to_ascii();
        lock(&self.asked).push((host.clone(), query.query_type(), sent.len()));
        message = message.into_response();
        let name = query.name().clone();
        let mut say = |name: &Name, ttl, data| {
            message.add_answer(Record::from_rdata(name.clone(), ttl, data));
        };
        match (host.as_str(), query.query_type()) {
            ("tree.example.", RecordType::A) => {
                let other = Name::from_ascii("cdn.example.").unwrap();
                say(&name, 300, RData::CNAME(CNAME(other.clone())));
                say(&other, 60, IpAddr::from([192, 0, 2, 7]).into());
            },
            ("tree.example.", RecordType::AAAA) => {
                say(&name, 120, IpAddr::V6(Ipv6Addr::LOCALHOST).into());
            },
            ("broken.example.", _) => {
                message.metadata.response_code = ResponseCode::ServFail;
            },
            _ => message.metadata.response_code = ResponseCode::NXDomain,
        }
        let body = Bytes::from(message.to_vec().unwrap());
        let kind = ("Content-Type".to_owned(), MESSAGE.to_owned());
        Box::pin(async { Ok(RawResponse::once(200, vec![kind], body)) })
    }
}

fn names(or_system: bool) -> (Arc<Service>, PrivateNames) {
    let service = Arc::new(Service::default());
    let url = Url::parse("https://names.example/dns-query").unwrap();
    let names = PrivateNames::new(url, service.clone(), or_system);
    (service, names)
}

#[tokio::test]
async fn both_kinds_of_address_are_asked_for_once_and_kept() {
    let (service, names) = names(false);
    let expected = [
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::from([192, 0, 2, 7]),
    ];
    let (first, second) = tokio::join!(
        names.addresses("tree.example"),
        names.addresses("Tree.Example")
    );
    assert_eq!(first.unwrap(), expected);
    assert_eq!(second.unwrap(), expected);
    let asked = lock(&service.asked).clone();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(
        asked.iter().all(|(_, _, length)| *length == PADDED_TO),
        "{asked:?}"
    );
}

#[test]
fn an_answer_lasts_as_long_as_its_shortest_part() {
    let mut message = Message::response(0, OpCode::Query);
    let name = Name::from_ascii("tree.example.").unwrap();
    for (ttl, last) in [(300, 1), (90, 2)] {
        let address = IpAddr::from([192, 0, 2, last]);
        message.add_answer(Record::from_rdata(name.clone(), ttl, address.into()));
    }
    let answer = understand(&message.to_vec().unwrap().into(), 20).unwrap();
    assert_eq!((answer.found.len(), answer.lasts), (2, Some(70)));
    assert!(understand(&Bytes::from_static(b"<html>"), 0).is_none());
}

#[tokio::test]
async fn a_name_nobody_knows_has_no_address() {
    let (service, names) = names(false);
    for _ in 0..2 {
        assert_eq!(names.addresses("nobody.example").await, Ok(Vec::new()));
    }
    assert_eq!(lock(&service.asked).len(), 2);
}

#[tokio::test]
async fn a_failing_service_is_named_unless_the_system_may_help() {
    let (service, strict) = names(false);
    let expected = Err(WireError::NamesSilent("names.example".into()));
    assert_eq!(strict.addresses("broken.example").await, expected);
    service.silent.store(true, Ordering::SeqCst);
    assert_eq!(strict.addresses("tree.example").await, expected);
    let (service, helped) = names(true);
    service.silent.store(true, Ordering::SeqCst);
    for _ in 0..3 {
        assert!(helped.addresses("nobody.invalid").await.unwrap().is_empty());
    }
    assert_eq!(
        lock(&service.asked).len(),
        2,
        "a silent service rests for a while"
    );
}

#[tokio::test]
async fn names_of_this_network_never_leave_it() {
    let (service, names) = names(false);
    for host in [
        "printer",
        "printer.local",
        "nas.home.arpa",
        "wiki.internal.",
    ] {
        assert!(is_of_this_network(host), "{host}");
    }
    for host in ["tree.example", "mylocal.example", "notlocal", "a.xinternal"] {
        assert_eq!(is_of_this_network(host), !host.contains('.'), "{host}");
    }
    let _ = names.addresses("no-such-printer.local").await;
    assert!(lock(&service.asked).is_empty());
}
