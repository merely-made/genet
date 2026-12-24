use super::*;
use crate::{Asked, RequestFilter, Verdict};

#[derive(Default)]
struct Rules {
    blocked: Option<&'static str>,
    seen: Mutex<Vec<(String, Destination, Option<String>, Option<String>)>>,
}

impl RequestFilter for Rules {
    fn judge(&self, asked: &Asked<'_>) -> Verdict {
        self.seen.lock().unwrap().push((
            format!("{} {}", asked.method, asked.url),
            asked.destination,
            asked.origin.map(url::Origin::ascii_serialization),
            asked.visited_page.map(ToString::to_string),
        ));
        if asked.url.host_str() == self.blocked {
            return Verdict::Block;
        }
        match asked.url.query() {
            Some("tracked") => {
                let mut plain = asked.url.clone();
                plain.set_query(None);
                Verdict::Rewrite(plain)
            },
            _ => Verdict::Pass,
        }
    }
}

fn filtered(server: &Server, blocked: &'static str) -> (FetchContext, Arc<Rules>) {
    let rules = Arc::new(Rules {
        blocked: Some(blocked),
        ..Rules::default()
    });
    let mut cx = browser(server);
    cx.filter = rules.clone();
    (cx, rules)
}

#[tokio::test]
async fn a_blocked_request_never_leaves() {
    let server = Server::with([lasting(b"x")]);
    let (cx, rules) = filtered(&server, "cdn.example");
    let request = from(NEWS, PICTURE)
        .with_origin(NEWS.parse::<Url>().unwrap().origin())
        .with_destination(Destination::Image);
    assert!(fetch(request, &cx).await.is_network_error());
    assert_eq!(server.times(), 0);
    assert_eq!(
        *rules.seen.lock().unwrap(),
        [(
            format!("GET {PICTURE}"),
            Destination::Image,
            Some("https://news.example".to_owned()),
            Some(NEWS.to_owned())
        )]
    );
}

#[tokio::test]
async fn a_redirect_is_judged_by_where_it_leads() {
    let server = Server::with([
        reply(302, &[("location", "https://ads.example/x")], b""),
        lasting(b"x"),
    ]);
    let (cx, _) = filtered(&server, "ads.example");
    let answer = fetch(from(NEWS, PICTURE), &cx).await;
    assert!(answer.is_network_error());
    assert_eq!(answer.filtered.unwrap().as_str(), "https://ads.example/x");
    assert_eq!(server.times(), 1);
}

#[tokio::test]
async fn a_kept_answer_is_judged_again() {
    let server = Server::with([lasting(b"x")]);
    let mut cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("x"));
    cx.filter = Arc::new(Rules {
        blocked: Some("cdn.example"),
        ..Rules::default()
    });
    assert!(fetch(from(NEWS, PICTURE), &cx).await.is_network_error());
}

#[tokio::test]
async fn a_filter_can_change_the_address() {
    let server = Server::with([lasting(b"x")]);
    let (cx, _) = filtered(&server, "ads.example");
    let answer = fetch(from(NEWS, &format!("{PICTURE}?tracked")), &cx).await;
    assert_eq!(server.asked.lock().unwrap()[0].url.as_str(), PICTURE);
    assert_eq!(answer.url_list.last().unwrap().as_str(), PICTURE);
}
