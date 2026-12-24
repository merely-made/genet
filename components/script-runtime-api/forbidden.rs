const HEADERS: [&str; 22] = [
    "accept-charset",
    "accept-encoding",
    "access-control-request-headers",
    "access-control-request-method",
    "connection",
    "content-length",
    "cookie",
    "cookie2",
    "date",
    "dnt",
    "expect",
    "host",
    "keep-alive",
    "origin",
    "permissions-policy",
    "referer",
    "set-cookie",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "via",
];

const METHOD_OVERRIDES: [&str; 3] = [
    "x-http-method",
    "x-http-method-override",
    "x-method-override",
];

const METHODS: [&str; 3] = ["CONNECT", "TRACE", "TRACK"];

pub(crate) fn is_header(name: &str, value: &str) -> bool {
    let name = name.to_ascii_lowercase();
    HEADERS.contains(&name.as_str())
        || name.starts_with("proxy-")
        || name.starts_with("sec-")
        || (METHOD_OVERRIDES.contains(&name.as_str())
            && value.split(',').any(|method| is_method(method.trim())))
}

pub(crate) fn is_method(method: &str) -> bool {
    METHODS
        .iter()
        .any(|forbidden| method.eq_ignore_ascii_case(forbidden))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_may_not_state_what_the_browser_says_for_it() {
        for (name, value) in [
            ("Cookie", "a=1"),
            ("ORIGIN", "https://other.test"),
            ("Sec-Fetch-Site", "none"),
            ("Proxy-Authorization", "x"),
            ("X-HTTP-Method-Override", "get, Trace"),
        ] {
            assert!(is_header(name, value), "{name}");
        }
        for (name, value) in [
            ("Accept", "text/html"),
            ("X-HTTP-Method-Override", "PATCH"),
            ("X-Sec-Note", "x"),
        ] {
            assert!(!is_header(name, value), "{name}");
        }
        assert!(is_method("trace") && is_method("CONNECT") && !is_method("PATCH"));
    }
}
