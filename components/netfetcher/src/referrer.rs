use url::Url;

use crate::request::ReferrerPolicy;

pub(crate) fn referrer_header(
    referrer: &Url,
    target: &Url,
    policy: ReferrerPolicy,
) -> Option<String> {
    genet_host_api::referrer::shown(referrer, target, policy.as_str())
}

pub(crate) fn parse_policy(token: &str) -> Option<ReferrerPolicy> {
    use ReferrerPolicy::*;
    Some(match token.trim().to_ascii_lowercase().as_str() {
        "no-referrer" => NoReferrer,
        "no-referrer-when-downgrade" => NoReferrerWhenDowngrade,
        "same-origin" => SameOrigin,
        "origin" => Origin,
        "strict-origin" => StrictOrigin,
        "origin-when-cross-origin" => OriginWhenCrossOrigin,
        "strict-origin-when-cross-origin" => StrictOriginWhenCrossOrigin,
        "unsafe-url" => UnsafeUrl,
        _ => return None,
    })
}

pub(crate) fn policy_from_header(current: ReferrerPolicy, header_value: &str) -> ReferrerPolicy {
    header_value
        .split(',')
        .rev()
        .find_map(parse_policy)
        .unwrap_or(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn http_requests_omit_non_web_referrers() {
        let target = url("https://example.test/child");
        for source in [
            "file:///private/document.html",
            "data:text/html,parent",
            "about:blank",
            "blob:https://example.test/local",
            "gemini://example.test/private",
        ] {
            for policy in [
                ReferrerPolicy::UnsafeUrl,
                ReferrerPolicy::NoReferrerWhenDowngrade,
                ReferrerPolicy::Empty,
            ] {
                assert_eq!(referrer_header(&url(source), &target, policy), None);
            }
        }
    }

    #[test]
    fn a_referrer_over_4096_bytes_is_cut_to_its_origin() {
        let target = url("http://b.test/");
        for path_len in [
            4096 - "http://a.test/".len() - 1,
            4096 - "http://a.test/".len(),
        ] {
            let at_limit = url(&format!("http://a.test/{}", "A".repeat(path_len)));
            assert!(at_limit.as_str().len() <= 4096);
            assert_eq!(
                referrer_header(&at_limit, &target, ReferrerPolicy::UnsafeUrl),
                Some(at_limit.as_str().to_owned()),
                "up to 4096 bytes is kept whole"
            );
        }
        let over = url(&format!("http://a.test/{}", "A".repeat(4096)));
        assert!(over.as_str().len() > 4096);
        for policy in [
            ReferrerPolicy::UnsafeUrl,
            ReferrerPolicy::NoReferrerWhenDowngrade,
        ] {
            assert_eq!(
                referrer_header(&over, &target, policy),
                Some("http://a.test/".to_owned()),
                "{policy:?}"
            );
        }
        assert_eq!(
            referrer_header(&over, &url("http://a.test/x"), ReferrerPolicy::SameOrigin),
            Some("http://a.test/".to_owned())
        );
        assert_eq!(
            referrer_header(&over, &target, ReferrerPolicy::NoReferrer),
            None
        );
    }

    #[test]
    fn default_policy_is_strict_origin_when_cross_origin() {
        let r = url("http://a.test/page?x=1");
        assert_eq!(
            referrer_header(&r, &url("http://a.test/other"), ReferrerPolicy::Empty),
            Some("http://a.test/page?x=1".to_owned())
        );
        assert_eq!(
            referrer_header(&r, &url("http://b.test/x"), ReferrerPolicy::Empty),
            Some("http://a.test/".to_owned())
        );
    }

    #[test]
    fn policy_variants() {
        let r = url("http://a.test/p");
        let cross = url("http://b.test/");
        assert_eq!(
            referrer_header(&r, &cross, ReferrerPolicy::NoReferrer),
            None
        );
        assert_eq!(
            referrer_header(&r, &cross, ReferrerPolicy::UnsafeUrl),
            Some("http://a.test/p".to_owned())
        );
        assert_eq!(
            referrer_header(&r, &cross, ReferrerPolicy::Origin),
            Some("http://a.test/".to_owned())
        );
        assert_eq!(
            referrer_header(&r, &cross, ReferrerPolicy::SameOrigin),
            None
        );
        assert_eq!(
            referrer_header(&r, &cross, ReferrerPolicy::OriginWhenCrossOrigin),
            Some("http://a.test/".to_owned())
        );
    }

    #[test]
    fn https_to_http_downgrade_drops_referrer() {
        let r = url("https://a.test/p");
        let http = url("http://a.test/x");
        assert_eq!(
            referrer_header(&r, &http, ReferrerPolicy::NoReferrerWhenDowngrade),
            None
        );
        assert_eq!(
            referrer_header(&r, &http, ReferrerPolicy::StrictOrigin),
            None
        );
    }

    #[test]
    fn response_header_last_valid_token_wins() {
        let p = policy_from_header(ReferrerPolicy::SameOrigin, "no-referrer, bogus, origin");
        assert_eq!(p, ReferrerPolicy::Origin);
        assert_eq!(
            policy_from_header(ReferrerPolicy::SameOrigin, ""),
            ReferrerPolicy::SameOrigin
        );
    }
}
