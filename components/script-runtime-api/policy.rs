use genet_host_api::referrer_policy;
pub(crate) use genet_host_api::referrer_policy::{
    from_attribute as parse_attribute, from_header as parse_header,
};
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use serde::{Deserialize, Serialize};

use crate::HostState;

pub fn early_referrer_policy(headers: &[(String, String)], source: &str) -> &'static str {
    let metas = genet_scripted_dom::meta_keywords(source, "referrer");
    referrer_policy::of_document(headers, metas.iter().map(String::as_str))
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

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct DocumentPolicy {
    pub referrer_policy: String,
    pub upgrade_insecure_requests: bool,
    pub block_all_mixed_content: bool,
}

pub(crate) fn document_policy(host: &HostState) -> DocumentPolicy {
    let mut found = host.inherited_policy.clone();
    let mut csp: Vec<&str> = Vec::new();
    let own = match host.early_referrer_policy.as_str() {
        "" => referrer_policy::from_headers(&host.document_response_headers),
        early => early,
    };
    let mut policy = if own.is_empty() {
        &host.inherited_policy.referrer_policy
    } else {
        own
    };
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
                if let Some(parsed) = content.and_then(referrer_policy::from_meta) {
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
    found.upgrade_insecure_requests |= csp
        .iter()
        .any(|v| csp_names(v, "upgrade-insecure-requests"));
    found.block_all_mixed_content |= csp.iter().any(|v| csp_names(v, "block-all-mixed-content"));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_is_known_before_a_document_is_parsed() {
        let sent = [("Referrer-Policy".to_owned(), "origin".to_owned())];
        assert_eq!(early_referrer_policy(&sent, "<p>x</p>"), "origin");
        assert_eq!(
            early_referrer_policy(&sent, "<meta name=referrer content=never>"),
            "no-referrer"
        );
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
}
