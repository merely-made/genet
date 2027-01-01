use crate::Destination;

/// Whether a server that wants its types to be taken at their word sends something else than CSS to
/// a page that asked for a style sheet. Scripts are judged where they are run.
pub(super) fn refuses_sheet(destination: Destination, headers: &[(String, String)]) -> bool {
    let values = |name: &'static str| {
        let lines = headers
            .iter()
            .filter(move |(other, _)| other.eq_ignore_ascii_case(name));
        lines.flat_map(|(_, value)| value.split(',')).map(str::trim)
    };
    let is_strict = || {
        let first = values("x-content-type-options").next();
        first.is_some_and(|value| value.eq_ignore_ascii_case("nosniff"))
    };
    let is_css = || {
        let types = values("content-type").filter_map(|value| value.split(';').next());
        let named = types
            .map(str::trim)
            .filter(|value| value.contains('/') && *value != "*/*")
            .last();
        named.is_some_and(|value| value.eq_ignore_ascii_case("text/css"))
    };
    destination == Destination::Style && is_strict() && !is_css()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_refused(destination: Destination, headers: &[(&str, &str)]) -> bool {
        let owned = |&(name, value): &(&str, &str)| (name.to_owned(), value.to_owned());
        refuses_sheet(destination, &headers.iter().map(owned).collect::<Vec<_>>())
    }

    #[test]
    fn only_css_is_a_sheet_for_a_strict_server() {
        let strict = ("X-Content-Type-Options", "NoSniff, x");
        let refused = |content_type| {
            is_refused(
                Destination::Style,
                &[strict, ("content-type", content_type)],
            )
        };
        assert!(!refused("Text/CSS; charset=utf-8"));
        assert!(!refused("text/plain, text/css"));
        assert!(!refused("text/css, oops"));
        assert!(!refused("text/css, */*;q=1"));
        assert!(refused("text/css, text/plain"));
        assert!(refused("oops"));
        assert!(is_refused(Destination::Style, &[strict]));
    }

    #[test]
    fn others_may_be_wrong_about_their_types() {
        let plain = ("content-type", "text/plain");
        assert!(!is_refused(Destination::Style, &[plain]));
        let loose = ("x-content-type-options", "x, nosniff");
        assert!(!is_refused(Destination::Style, &[loose, plain]));
        let strict = ("x-content-type-options", "nosniff");
        assert!(!is_refused(Destination::Image, &[strict, plain]));
    }
}
