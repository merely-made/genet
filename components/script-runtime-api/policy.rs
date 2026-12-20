use layout_dom_api::{LayoutDom, LocalName, Namespace};

use crate::HostState;

const POLICIES: [&str; 8] = [
    "no-referrer",
    "no-referrer-when-downgrade",
    "same-origin",
    "origin",
    "strict-origin",
    "origin-when-cross-origin",
    "strict-origin-when-cross-origin",
    "unsafe-url",
];

fn keyword(token: &str) -> Option<&'static str> {
    parse_attribute(token.trim())
}

pub(crate) fn parse_attribute(value: &str) -> Option<&'static str> {
    POLICIES
        .iter()
        .copied()
        .find(|policy| value.eq_ignore_ascii_case(policy))
}

pub(crate) fn parse_header(value: &str) -> Option<&'static str> {
    value.split(',').rev().find_map(keyword)
}

pub(crate) fn parse_meta(content: &str) -> Option<&'static str> {
    let token = content.trim().to_ascii_lowercase();
    match token.as_str() {
        "never" => Some("no-referrer"),
        "always" => Some("unsafe-url"),
        "origin-when-crossorigin" => Some("origin-when-cross-origin"),
        "default" => Some(""),
        other => keyword(other),
    }
}

pub(crate) fn csp_names(value: &str, directive: &str) -> bool {
    value.split(',').any(|policy| {
        policy.split(';').any(|d| {
            d.split_ascii_whitespace()
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(directive))
        })
    })
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct DocumentPolicy {
    pub referrer_policy: String,
    pub upgrade_insecure_requests: bool,
    pub block_all_mixed_content: bool,
}

pub(crate) fn document_policy(host: &HostState) -> DocumentPolicy {
    let mut found = DocumentPolicy::default();
    let mut csp: Vec<&str> = Vec::new();
    let mut policy = host
        .document_response_headers
        .iter()
        .rev()
        .find(|(name, _)| name.eq_ignore_ascii_case("referrer-policy"))
        .and_then(|(_, value)| parse_header(value))
        .unwrap_or("");
    csp.extend(
        host.document_response_headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("content-security-policy"))
            .map(|(_, value)| value.as_str()),
    );
    let dom = &host.dom;
    let html = Namespace::from("");
    let (name_attr, content_attr, equiv_attr) = (
        LocalName::from("name"),
        LocalName::from("content"),
        LocalName::from("http-equiv"),
    );
    let mut stack = vec![dom.document()];
    while let Some(node) = stack.pop() {
        if dom
            .element_name(node)
            .is_some_and(|name| name.local.as_str() == "meta")
        {
            let content = dom.attribute(node, &html, &content_attr);
            let is_referrer = dom
                .attribute(node, &html, &name_attr)
                .is_some_and(|name| name.eq_ignore_ascii_case("referrer"));
            if is_referrer {
                if let Some(parsed) = content.and_then(parse_meta) {
                    policy = parsed;
                }
            }
            let is_csp = dom
                .attribute(node, &html, &equiv_attr)
                .is_some_and(|equiv| equiv.eq_ignore_ascii_case("content-security-policy"));
            if is_csp {
                if let Some(content) = content {
                    csp.push(content);
                }
            }
        }
        let children: Vec<_> = dom.dom_children(node).collect();
        stack.extend(children.into_iter().rev());
    }
    found.referrer_policy = policy.to_owned();
    found.upgrade_insecure_requests = csp
        .iter()
        .any(|v| csp_names(v, "upgrade-insecure-requests"));
    found.block_all_mixed_content = csp.iter().any(|v| csp_names(v, "block-all-mixed-content"));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_known_header_token_wins() {
        assert_eq!(parse_header("origin"), Some("origin"));
        assert_eq!(parse_header("no-referrer, unsafe-url"), Some("unsafe-url"));
        assert_eq!(parse_header("unsafe-url, bogus"), Some("unsafe-url"));
        assert_eq!(parse_header("  Same-Origin "), Some("same-origin"));
        assert_eq!(parse_header("bogus"), None);
        assert_eq!(parse_header(""), None);
    }

    #[test]
    fn csp_directives_are_found_by_name_across_policies() {
        assert!(csp_names(
            "upgrade-insecure-requests",
            "upgrade-insecure-requests"
        ));
        assert!(csp_names(
            "default-src 'self'; Upgrade-Insecure-Requests",
            "upgrade-insecure-requests"
        ));
        assert!(csp_names(
            "img-src *, block-all-mixed-content",
            "block-all-mixed-content"
        ));
        assert!(!csp_names(
            "default-src 'self'",
            "upgrade-insecure-requests"
        ));
        assert!(!csp_names(
            "script-src upgrade-insecure-requests.example",
            "upgrade-insecure-requests"
        ));
        assert!(!csp_names("", "block-all-mixed-content"));
    }

    #[test]
    fn meta_accepts_the_legacy_spellings() {
        assert_eq!(parse_meta("never"), Some("no-referrer"));
        assert_eq!(parse_meta("always"), Some("unsafe-url"));
        assert_eq!(
            parse_meta("origin-when-crossorigin"),
            Some("origin-when-cross-origin")
        );
        assert_eq!(parse_meta("default"), Some(""));
        assert_eq!(parse_meta("strict-origin"), Some("strict-origin"));
        assert_eq!(parse_meta("no-referrer, origin"), None);
        assert_eq!(parse_meta("bogus"), None);
    }
}
