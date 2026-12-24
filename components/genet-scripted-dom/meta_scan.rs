use crate::html_encoding::{attribute, space};

const TEXT_ONLY: [&[u8]; 9] = [
    b"script",
    b"style",
    b"title",
    b"textarea",
    b"template",
    b"xmp",
    b"iframe",
    b"noembed",
    b"noframes",
];

pub fn meta_keywords(source: &str, name: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = source.get(at..).and_then(|rest| rest.find('<')) {
        at += start + 1;
        if bytes[at..].starts_with(b"!--") {
            let Some(end) = source[at + 1..].find("-->") else {
                break;
            };
            at += end + 4;
            continue;
        }
        let tag = tag_name(&bytes[at..]);
        let after = if tag.eq_ignore_ascii_case(b"meta") {
            at += tag.len();
            keyword_of(bytes, &mut at, name).map(|keyword| {
                found.extend(keyword);
                at
            })
        } else if let Some(text_only) = TEXT_ONLY
            .into_iter()
            .find(|known| tag.eq_ignore_ascii_case(known))
        {
            after_tag(bytes, at).and_then(|content| end_of(source, content, text_only))
        } else if tag.is_empty() {
            Some(at)
        } else {
            after_tag(bytes, at)
        };
        match after {
            Some(after) => at = after,
            None => break,
        }
    }
    found
}

fn tag_name(bytes: &[u8]) -> &[u8] {
    let named = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'/' | b'!' | b'?'));
    let length = if named {
        bytes
            .iter()
            .skip(1)
            .take_while(|byte| !space(**byte) && !matches!(byte, b'>' | b'/'))
            .count()
            + 1
    } else {
        0
    };
    &bytes[..length]
}

fn keyword_of(bytes: &[u8], at: &mut usize, wanted: &str) -> Option<Option<String>> {
    let mut name = None;
    let mut content = None;
    while let Some((attribute, value)) = attribute(bytes, at).ok()? {
        match attribute.as_slice() {
            b"name" => _ = name.get_or_insert(value),
            b"content" => _ = content.get_or_insert(value),
            _ => {},
        }
    }
    let asked = name.is_some_and(|name| name.eq_ignore_ascii_case(wanted.as_bytes()));
    Some(
        content
            .filter(|_| asked)
            .and_then(|content| String::from_utf8(content).ok()),
    )
}

fn after_tag(bytes: &[u8], mut at: usize) -> Option<usize> {
    let mut value_next = false;
    loop {
        let byte = *bytes.get(at)?;
        at += 1;
        match byte {
            b'>' => return Some(at),
            b'"' | b'\'' if value_next => {
                at += bytes[at..].iter().position(|other| *other == byte)? + 1;
                value_next = false;
            },
            b'=' => value_next = true,
            byte if space(byte) => {},
            _ => value_next = false,
        }
    }
}

fn end_of(source: &str, content: usize, tag: &[u8]) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut at = content;
    loop {
        at += source.get(at..)?.find("</")? + 2;
        let end = at + tag.len();
        if bytes
            .get(at..end)
            .is_some_and(|name| name.eq_ignore_ascii_case(tag))
        {
            return after_tag(bytes, end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::meta_keywords;

    #[test]
    fn every_named_meta_is_found_in_order() {
        let source = "<!doctype html><html lang=en><head><meta charset=utf-8>\
            <META Content='No-Referrer' NAME=referrer><meta name=viewport content=x>\
            <meta name=\"Referrer\" content=\"origin\"/></head><body><p>é</p>\
            <meta name=referrer content=same-origin></body>";
        assert_eq!(
            meta_keywords(source, "referrer"),
            ["no-referrer", "origin", "same-origin"]
        );
        assert_eq!(meta_keywords(source, "viewport"), ["x"]);
        assert!(meta_keywords(source, "author").is_empty());
    }

    #[test]
    fn text_that_only_looks_like_a_meta_is_left_alone() {
        for hidden in [
            "<!-- <meta name=referrer content=origin> -->",
            "<script>'<meta name=referrer content=origin>'</script>",
            "<style>/* <meta name=referrer content=origin> */</STYLE >",
            "<title><meta name=referrer content=origin></title>",
            "<template><meta name=referrer content=origin></template>",
            "<p title='<meta name=referrer content=origin>'>x</p>",
            "<p title = \"a>b<meta name=referrer content=origin>\">x</p>",
            "<metadata name=referrer content=origin></metadata>",
            "1 < 2 <3",
        ] {
            let source = format!("{hidden}<meta name=referrer content=never>");
            assert_eq!(meta_keywords(&source, "referrer"), ["never"], "{hidden}");
        }
    }

    #[test]
    fn a_document_that_stops_early_ends_the_scan() {
        for source in [
            "",
            "<",
            "<meta",
            "<meta name=referrer content=origin",
            "<!--",
            "<script>",
            "<script",
            "<p title='",
            "</",
            "<!",
        ] {
            assert!(meta_keywords(source, "referrer").is_empty(), "{source}");
        }
        assert_eq!(
            meta_keywords("<!--><meta name=referrer content=origin>", "referrer"),
            ["origin"]
        );
    }
}
