use genet_host_api::ResourceResponse;

use crate::remote_origin;

/// Which answers may be read as style sheets.
#[derive(Clone, Copy, Default)]
pub(crate) struct SheetTypes<'a> {
    /// The address of a page in quirks mode. Its own site may send sheets as anything.
    pub(crate) quirky_page: Option<&'a str>,
}

impl SheetTypes<'_> {
    /// An answer that names no type, or something that isn't a type, counts as CSS.
    pub(crate) fn accept(&self, response: &ResourceResponse) -> bool {
        let named = response.content_type.as_deref().and_then(essence);
        named.is_none_or(|named| named.eq_ignore_ascii_case("text/css"))
            || self
                .quirky_page
                .is_some_and(|page| is_same_origin(page, &response.final_url))
    }
}

/// The type without its parameters, if it is one.
fn essence(content_type: &str) -> Option<&str> {
    let essence = content_type.split(';').next()?.trim();
    let (kind, name) = essence.split_once('/')?;
    (is_token(kind) && is_token(name)).then_some(essence)
}

fn is_token(word: &str) -> bool {
    let is_mark = |byte| b"!#$%&'*+-.^_`|~".contains(&byte);
    let is_part = |byte: u8| byte.is_ascii_alphanumeric() || is_mark(byte);
    !word.is_empty() && word.bytes().all(is_part)
}

fn is_same_origin(first: &str, second: &str) -> bool {
    let origin = |address| Some(&address[..remote_origin(address)?.1]);
    let same = |first: &str, second: &str| first.eq_ignore_ascii_case(second);
    matches!((origin(first), origin(second)), (Some(first), Some(second)) if same(first, second))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://page.test/dir/index.html";

    fn accepts(quirky_page: Option<&str>, url: &str, content_type: Option<&str>) -> bool {
        let mut response = ResourceResponse::new(url, Vec::new());
        response.content_type = content_type.map(str::to_owned);
        SheetTypes { quirky_page }.accept(&response)
    }

    #[test]
    fn only_css_and_answers_without_a_type_are_sheets() {
        let sheet = "https://page.test/a.css";
        let accepted = [
            None,
            Some(""),
            Some("oops"),
            Some("/css"),
            Some("TEXT/css; charset=utf-8"),
        ];
        for content_type in accepted {
            assert!(accepts(None, sheet, content_type), "{content_type:?}");
        }
        for content_type in ["text/plain", "text/css2", "application/octet-stream"] {
            assert!(!accepts(None, sheet, Some(content_type)), "{content_type}");
        }
    }

    #[test]
    fn a_page_in_quirks_mode_takes_anything_from_its_own_site() {
        let accepts = |url| accepts(Some(PAGE), url, Some("text/plain"));
        assert!(accepts("https://page.test/a.css"));
        assert!(!accepts("https://page.test:8443/a.css"));
        assert!(!accepts("http://page.test/a.css"));
        assert!(!accepts("https://other.test/a.css"));
        assert!(!accepts("data:text/plain,p{}"));
    }
}
