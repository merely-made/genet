use layout_dom_api::{LayoutDom, NodeKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextDirective {
    pub prefix: Option<String>,
    pub start: String,
    pub end: Option<String>,
    pub suffix: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NavigationFragment {
    pub script_visible_url: String,
    pub resource_url: String,
    pub element_fragment: Option<String>,
    pub text_directives: Vec<TextDirective>,
}

impl NavigationFragment {
    pub fn response_address(request_url: &str, response_url: &str) -> String {
        if !response_url.contains('#')
            && let Some((_, fragment)) = request_url.split_once('#')
        {
            return format!("{response_url}#{fragment}");
        }
        response_url.to_owned()
    }

    pub fn parse(url: &str) -> Self {
        let Some((resource_url, raw_fragment)) = url.split_once('#') else {
            return Self {
                script_visible_url: url.to_owned(),
                resource_url: url.to_owned(),
                element_fragment: None,
                text_directives: Vec::new(),
            };
        };
        let Some((element, directive)) = raw_fragment.split_once(":~:") else {
            return Self {
                script_visible_url: url.to_owned(),
                resource_url: resource_url.to_owned(),
                element_fragment: (!raw_fragment.is_empty()).then(|| raw_fragment.to_owned()),
                text_directives: Vec::new(),
            };
        };
        Self {
            script_visible_url: format!("{resource_url}#{element}"),
            resource_url: resource_url.to_owned(),
            element_fragment: (!element.is_empty()).then(|| element.to_owned()),
            text_directives: parse_fragment_directive(directive),
        }
    }
}

/// The element that a fragment points to: the one with that `id`, or else the first `a` with that
/// `name`.
pub fn fragment_target<D: LayoutDom>(dom: &D, fragment: &str) -> Option<D::NodeId> {
    element_named(dom, fragment).or_else(|| element_named(dom, &percent_decoded(fragment)?))
}

fn element_named<D: LayoutDom>(dom: &D, name: &str) -> Option<D::NodeId> {
    let mut anchor = None;
    let mut waiting = vec![dom.document()];
    while let Some(id) = waiting.pop() {
        if dom.kind(id) == NodeKind::Element {
            let has = |local: &str| {
                dom.attributes(id).any(|attribute| {
                    attribute.name.ns.is_empty()
                        && attribute.name.local.as_str() == local
                        && attribute.value == name
                })
            };
            if has("id") {
                return Some(id);
            }
            let is_anchor = || dom.element_name(id).is_some_and(|name| &*name.local == "a");
            if anchor.is_none() && is_anchor() && has("name") {
                anchor = Some(id);
            }
        }
        let from = waiting.len();
        waiting.extend(dom.dom_children(id));
        waiting[from..].reverse();
    }
    anchor
}

fn percent_decoded(text: &str) -> Option<String> {
    let source = text.as_bytes();
    let mut bytes = Vec::with_capacity(source.len());
    let mut index = 0;
    while let Some(&byte) = source.get(index) {
        let digit = |offset| source.get(index + offset).copied().and_then(hex_value);
        match (byte, digit(1), digit(2)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high << 4) | low);
                index += 3;
            },
            _ => {
                bytes.push(byte);
                index += 1;
            },
        }
    }
    (bytes != source).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

pub fn parse_fragment_directive(fragment_directive: &str) -> Vec<TextDirective> {
    fragment_directive
        .split('&')
        .filter_map(|directive| directive.strip_prefix("text="))
        .filter_map(parse_text_directive)
        .collect()
}

pub fn parse_text_directive(value: &str) -> Option<TextDirective> {
    let mut terms = value.split(',').collect::<Vec<_>>();
    if terms.is_empty() || terms.len() > 4 {
        return None;
    }

    let prefix = if terms.first()?.ends_with('-') {
        let term = terms.remove(0);
        let prefix = term.strip_suffix('-')?;
        Some(decode_text_term(prefix)?)
    } else {
        None
    };
    let suffix = if terms.last()?.starts_with('-') {
        let term = terms.pop()?;
        let suffix = term.strip_prefix('-')?;
        Some(decode_text_term(suffix)?)
    } else {
        None
    };
    if terms.is_empty() || terms.len() > 2 {
        return None;
    }
    let start = decode_text_term(terms[0])?;
    let end = if terms.len() == 2 {
        Some(decode_text_term(terms[1])?)
    } else {
        None
    };

    Some(TextDirective {
        prefix,
        start,
        end,
        suffix,
    })
}

fn decode_text_term(term: &str) -> Option<String> {
    if term.is_empty() || term.contains('-') || term.contains(',') || term.contains('&') {
        return None;
    }
    let mut bytes = Vec::with_capacity(term.len());
    let source = term.as_bytes();
    let mut index = 0;
    while index < source.len() {
        match source[index] {
            b'%' => {
                let high = *source.get(index + 1)?;
                let low = *source.get(index + 2)?;
                bytes.push((hex_value(high)? << 4) | hex_value(low)?);
                index += 3;
            },
            byte if is_text_directive_explicit_byte(byte) => {
                bytes.push(byte);
                index += 1;
            },
            _ => return None,
        }
    }
    String::from_utf8(bytes).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn is_text_directive_explicit_byte(byte: u8) -> bool {
    matches!(byte,
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' |
        b'!' | b'$' | b'\'' | b'(' | b')' | b'*' | b'+' | b'.' | b'/' |
        b':' | b';' | b'=' | b'?' | b'@' | b'_' | b'~'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_directive_shapes_and_percent_decodes_utf8() {
        assert_eq!(
            parse_text_directive("start"),
            Some(TextDirective {
                prefix: None,
                start: "start".to_owned(),
                end: None,
                suffix: None,
            })
        );
        assert_eq!(
            parse_text_directive("start,end"),
            Some(TextDirective {
                prefix: None,
                start: "start".to_owned(),
                end: Some("end".to_owned()),
                suffix: None,
            })
        );
        assert_eq!(
            parse_text_directive("before-,start,-after"),
            Some(TextDirective {
                prefix: Some("before".to_owned()),
                start: "start".to_owned(),
                end: None,
                suffix: Some("after".to_owned()),
            })
        );
        assert_eq!(
            parse_text_directive("before-,start,end,-after"),
            Some(TextDirective {
                prefix: Some("before".to_owned()),
                start: "start".to_owned(),
                end: Some("end".to_owned()),
                suffix: Some("after".to_owned()),
            })
        );
        assert_eq!(
            parse_text_directive("caf%C3%A9"),
            Some(TextDirective {
                prefix: None,
                start: "café".to_owned(),
                end: None,
                suffix: None,
            })
        );
    }

    #[test]
    fn a_fragment_points_to_an_id_before_a_name_and_may_be_encoded() {
        let dom = genet_static_dom::StaticDocument::parse(
            r#"<a name="both">a</a><p id="both">b</p><a name="old">c</a><p id="ä b">d</p>"#,
        );
        let text = |fragment| fragment_target(&dom, fragment).map(|id| dom.child_text_content(id));
        assert_eq!(text("both").as_deref(), Some("b"));
        assert_eq!(text("old").as_deref(), Some("c"));
        assert_eq!(text("%C3%A4%20b").as_deref(), Some("d"));
        assert_eq!(text("100%"), None);
    }

    #[test]
    fn rejects_malformed_text_directives() {
        for value in [
            "",
            "-prefix",
            "start,",
            "prefix--,start",
            "start,-",
            "a,b,c",
        ] {
            assert!(parse_text_directive(value).is_none(), "{value}");
        }
        assert!(parse_text_directive("bad%ZZ").is_none());
        assert!(parse_text_directive("raw text").is_none());
    }

    #[test]
    fn preserves_element_fragment_and_hides_directive_from_scripts() {
        let navigation = NavigationFragment::parse(
            "https://example.test/article#section:~:text=first&unknown&text=second",
        );
        assert_eq!(navigation.resource_url, "https://example.test/article");
        assert_eq!(
            navigation.script_visible_url,
            "https://example.test/article#section"
        );
        assert_eq!(navigation.element_fragment.as_deref(), Some("section"));
        assert_eq!(
            navigation
                .text_directives
                .iter()
                .map(|directive| directive.start.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
    }
}
