use url::Url;

const JAVASCRIPT: [&str; 16] = [
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

pub(crate) fn is_javascript(essence: &str) -> bool {
    JAVASCRIPT
        .iter()
        .any(|known| essence.eq_ignore_ascii_case(known))
}

pub(crate) fn is_json(essence: &str) -> bool {
    matches!(essence, "application/json" | "text/json") || essence.ends_with("+json")
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn is_token(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

pub(crate) fn essence(value: &str) -> Option<String> {
    let (kind, rest) = value.trim_matches(is_space).split_once('/')?;
    let subtype = rest
        .split(';')
        .next()
        .unwrap_or_default()
        .trim_end_matches(is_space);
    (is_token(kind) && is_token(subtype)).then(|| format!("{kind}/{subtype}").to_ascii_lowercase())
}

fn split_list(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut quoted, mut escaped) = (0, false, false);
    for (index, c) in value.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&value[start..index]);
                start = index + 1;
            },
            _ => {},
        }
    }
    parts.push(&value[start..]);
    parts
}

pub(crate) fn of_response(headers: &[(String, String)]) -> Option<String> {
    headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .flat_map(|(_, value)| split_list(value))
        .filter_map(essence)
        .rfind(|essence| essence != "*/*")
}

pub(crate) fn of_local_file(url: &Url) -> Option<String> {
    if matches!(url.scheme(), "http" | "https" | "blob" | "data") {
        return None;
    }
    let extension = url.path().rsplit_once('.').map_or("", |(_, end)| end);
    let essence = match extension.to_ascii_lowercase().as_str() {
        "css" => "text/css",
        "json" => "application/json",
        "wasm" => "application/wasm",
        _ => "text/javascript",
    };
    Some(essence.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(values: &[&str]) -> Option<String> {
        let headers: Vec<_> = values
            .iter()
            .map(|value| ("Content-Type".to_owned(), (*value).to_owned()))
            .collect();
        of_response(&headers)
    }

    #[test]
    fn the_last_usable_content_type_counts() {
        assert_eq!(response(&[]), None);
        assert_eq!(response(&["", "bogus", "*/*"]), None);
        assert_eq!(
            response(&["text/plain", " Text/JavaScript ; charset=utf-8"]).as_deref(),
            Some("text/javascript")
        );
        assert_eq!(
            response(&["text/javascript, text/html;x=\",text/css\", nonsense"]).as_deref(),
            Some("text/html")
        );
    }

    #[test]
    fn only_local_files_are_typed_by_their_name() {
        let of = |url: &str| of_local_file(&Url::parse(url).unwrap());
        assert_eq!(of("https://a.test/x.js"), None);
        assert_eq!(of("file:///a/x.JSON").as_deref(), Some("application/json"));
        assert_eq!(
            of("file:///a/x.wasm?1").as_deref(),
            Some("application/wasm")
        );
        assert_eq!(of("file:///a.css/x").as_deref(), Some("text/javascript"));
    }

    #[test]
    fn javascript_types_match_without_case_and_nothing_else_does() {
        assert!(is_javascript("Text/JavaScript"));
        assert!(is_javascript("text/x-ecmascript"));
        assert!(!is_javascript("text/javascript; charset=utf-8"));
        assert!(!is_javascript("application/json"));
    }

    #[test]
    fn json_types_include_every_json_suffix() {
        assert!(is_json("application/json"));
        assert!(is_json("text/json"));
        assert!(is_json("application/geo+json"));
        assert!(!is_json("application/jsonp"));
        assert!(!is_json("text/javascript"));
    }
}
