use url::Url;

use crate::Request;
use crate::request::{Method, ReferrerPolicy, RequestMode};

pub(super) fn origin_header(
    request: &Request,
    url: &Url,
    method: &Method,
    wants_to_read: bool,
    origin_tainted: bool,
    policy: ReferrerPolicy,
) -> Option<String> {
    let origin = request.origin.as_ref()?;
    if !wants_to_read && matches!(method, Method::Get | Method::Head) {
        return None;
    }
    let withheld =
        origin_tainted || (request.mode != RequestMode::Cors && withholds(policy, origin, url));
    Some(if withheld {
        "null".to_owned()
    } else {
        origin.ascii_serialization()
    })
}

fn withholds(policy: ReferrerPolicy, origin: &url::Origin, url: &Url) -> bool {
    match policy {
        ReferrerPolicy::NoReferrer => true,
        ReferrerPolicy::SameOrigin => *origin != url.origin(),
        ReferrerPolicy::Empty
        | ReferrerPolicy::NoReferrerWhenDowngrade
        | ReferrerPolicy::StrictOrigin
        | ReferrerPolicy::StrictOriginWhenCrossOrigin => {
            matches!(origin, url::Origin::Tuple(scheme, ..) if scheme == "https")
                && url.scheme() != "https"
        },
        ReferrerPolicy::Origin
        | ReferrerPolicy::OriginWhenCrossOrigin
        | ReferrerPolicy::UnsafeUrl => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    fn sent(
        page: &str,
        to: &str,
        method: Method,
        mode: RequestMode,
        policy: ReferrerPolicy,
    ) -> Option<String> {
        let mut request = Request::get(url(to)).with_origin(url(page).origin());
        request.mode = mode;
        let crosses = request.origin != Some(request.url.origin());
        let reads = mode == RequestMode::Cors && crosses;
        origin_header(&request, &request.url, &method, reads, false, policy)
    }

    #[test]
    fn a_picture_from_another_site_does_not_say_who_asks() {
        let (page, other) = ("https://example.test/", "https://other.test/a.png");
        let policy = ReferrerPolicy::Empty;
        let get = |mode| sent(page, other, Method::Get, mode, policy);
        assert_eq!(get(RequestMode::NoCors), None);
        assert_eq!(get(RequestMode::Navigate), None);
        assert_eq!(
            get(RequestMode::Cors).as_deref(),
            Some("https://example.test")
        );
        assert_eq!(
            sent(page, page, Method::Get, RequestMode::Cors, policy),
            None
        );
    }

    #[test]
    fn a_form_says_who_asks_unless_the_page_withholds_it() {
        let page = "https://example.test/";
        let said = |to, mode, policy| sent(page, to, Method::Post, mode, policy).unwrap();
        let own = "https://example.test/form";
        let other = "https://other.test/form";
        let plain = "http://other.test/form";
        let named = "https://example.test";
        for (policy, to_own, to_other, to_plain) in [
            (ReferrerPolicy::Empty, named, named, "null"),
            (ReferrerPolicy::NoReferrer, "null", "null", "null"),
            (ReferrerPolicy::SameOrigin, named, "null", "null"),
            (ReferrerPolicy::StrictOrigin, named, named, "null"),
            (ReferrerPolicy::OriginWhenCrossOrigin, named, named, named),
            (ReferrerPolicy::UnsafeUrl, named, named, named),
        ] {
            for mode in [RequestMode::NoCors, RequestMode::Navigate] {
                let sent = [own, other, plain].map(|to| said(to, mode, policy));
                assert_eq!(sent, [to_own, to_other, to_plain], "{policy:?}");
            }
            assert_eq!(said(plain, RequestMode::Cors, policy), named, "{policy:?}");
        }
    }

    #[test]
    fn a_request_sent_round_by_another_site_is_from_nobody() {
        let mut request = Request::get(url("https://example.test/back"))
            .with_origin(url("https://example.test/").origin());
        request.mode = RequestMode::NoCors;
        let policy = ReferrerPolicy::Empty;
        let sent = origin_header(&request, &request.url, &Method::Post, false, true, policy);
        assert_eq!(sent.as_deref(), Some("null"));
    }
}
