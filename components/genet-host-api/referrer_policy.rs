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

pub fn from_attribute(value: &str) -> Option<&'static str> {
    POLICIES
        .into_iter()
        .find(|policy| value.eq_ignore_ascii_case(policy))
}

pub fn of_link(rel: Option<&str>, policy: Option<&str>) -> &'static str {
    let is_quiet = rel.is_some_and(|rel| {
        rel.split_ascii_whitespace()
            .any(|word| word.eq_ignore_ascii_case("noreferrer"))
    });
    if is_quiet {
        "no-referrer"
    } else {
        policy.and_then(from_attribute).unwrap_or("")
    }
}

pub fn from_header(value: &str) -> Option<&'static str> {
    value
        .split(',')
        .rev()
        .find_map(|token| from_attribute(token.trim()))
}

pub fn from_meta(content: &str) -> Option<&'static str> {
    let token = content.trim();
    [
        ("never", "no-referrer"),
        ("always", "unsafe-url"),
        ("origin-when-crossorigin", "origin-when-cross-origin"),
        ("default", ""),
    ]
    .into_iter()
    .find_map(|(old, policy)| token.eq_ignore_ascii_case(old).then_some(policy))
    .or_else(|| from_attribute(token))
}

pub fn from_headers(headers: &[(String, String)]) -> &'static str {
    headers
        .iter()
        .rev()
        .filter(|(name, _)| name.eq_ignore_ascii_case("referrer-policy"))
        .find_map(|(_, value)| from_header(value))
        .unwrap_or("")
}

pub fn of_document<'a>(
    headers: &[(String, String)],
    metas: impl IntoIterator<Item = &'a str>,
) -> &'static str {
    metas
        .into_iter()
        .filter_map(from_meta)
        .last()
        .unwrap_or_else(|| from_headers(headers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(value: &str) -> (String, String) {
        ("Referrer-Policy".into(), value.into())
    }

    #[test]
    fn the_last_known_header_token_wins() {
        assert_eq!(from_header("origin"), Some("origin"));
        assert_eq!(from_header("no-referrer, unsafe-url"), Some("unsafe-url"));
        assert_eq!(from_header("unsafe-url, bogus"), Some("unsafe-url"));
        assert_eq!(from_header("  Same-Origin "), Some("same-origin"));
        assert_eq!(from_header("bogus"), None);
        assert_eq!(from_header(""), None);
        assert_eq!(
            from_headers(&[header("no-referrer"), header("bogus")]),
            "no-referrer"
        );
        assert_eq!(from_headers(&[("server".into(), "origin".into())]), "");
    }

    #[test]
    fn a_meta_element_overrides_the_header_and_knows_the_old_spellings() {
        let sent = [header("unsafe-url")];
        assert_eq!(of_document(&sent, []), "unsafe-url");
        assert_eq!(of_document(&sent, ["never"]), "no-referrer");
        assert_eq!(of_document(&sent, ["never", "bogus"]), "no-referrer");
        assert_eq!(of_document(&sent, ["never", " Always "]), "unsafe-url");
        assert_eq!(of_document(&sent, ["default"]), "");
        assert_eq!(from_meta("strict-origin"), Some("strict-origin"));
        assert_eq!(from_meta("no-referrer, origin"), None);
        assert_eq!(
            of_document(&[], ["origin-when-crossorigin"]),
            "origin-when-cross-origin"
        );
    }
}
