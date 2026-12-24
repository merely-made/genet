use cssparser::{ParseError, Parser, Token};

use crate::ResourceKind;

pub(crate) fn stylesheet_urls(css: &str) -> Vec<(ResourceKind, String)> {
    let mut urls = Vec::new();
    collect(&mut Parser::new(css), Within::Rules, &mut urls);
    urls
}

#[derive(Clone, Copy, PartialEq)]
enum Within {
    Rules,
    FontFace,
    ImageSet,
}

impl Within {
    fn kind(self) -> ResourceKind {
        match self {
            Self::FontFace => ResourceKind::Font,
            Self::Rules | Self::ImageSet => ResourceKind::Image,
        }
    }

    fn function(self, name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        match self {
            Self::FontFace => Self::FontFace,
            _ if name == "image-set" || name == "-webkit-image-set" => Self::ImageSet,
            _ => Self::Rules,
        }
    }
}

fn collect(parser: &mut Parser<'_>, within: Within, urls: &mut Vec<(ResourceKind, String)>) {
    while let Ok(token) = parser.next().cloned() {
        match token {
            Token::UnquotedUrl(url) => urls.push((within.kind(), url.to_string())),
            Token::QuotedString(url) if within == Within::ImageSet => {
                urls.push((within.kind(), url.to_string()));
            },
            Token::AtKeyword(name) => {
                let body = if name.eq_ignore_ascii_case("font-face") {
                    Within::FontFace
                } else {
                    within
                };
                if skip_prelude(parser) {
                    nested(parser, body, urls);
                }
            },
            Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                if let Some(url) = quoted_url(parser) {
                    urls.push((within.kind(), url));
                }
            },
            Token::Function(name) => nested(parser, within.function(&name), urls),
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                nested(parser, within, urls);
            },
            _ => {},
        }
    }
}

fn nested(parser: &mut Parser<'_>, within: Within, urls: &mut Vec<(ResourceKind, String)>) {
    let _ = parser.parse_nested_block(|parser| {
        collect(parser, within, urls);
        Ok::<_, ParseError<()>>(())
    });
}

fn skip_prelude(parser: &mut Parser<'_>) -> bool {
    while let Ok(token) = parser.next() {
        match token {
            Token::CurlyBracketBlock => return true,
            Token::Semicolon => return false,
            _ => {},
        }
    }
    false
}

fn quoted_url(parser: &mut Parser<'_>) -> Option<String> {
    parser
        .parse_nested_block(|parser| {
            let url = parser.expect_string()?.to_string();
            while parser.next().is_ok() {}
            Ok::<_, ParseError<()>>(url)
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_decides_what_its_urls_are() {
        let found = stylesheet_urls(
            r#"@charset "utf-8";
            @import url(sheet.css);
            @namespace svg url(http://www.w3.org/2000/svg);
            /* url(comment.png) */
            a { background: URL( plain.png ), url("quo\74 ed.png"); content: "url(text.png)" }
            @font-face { font-family: A; src: local("url(b.ttf)"),
                url(face) format("woff2"), url('face.png') }
            @media screen {
                @FONT-FACE { src: url("data:application/octet-stream;base64,AA)") }
                b { mask: image-set("one.png" 1x, url(two.png) type("image/png") 2x) }
            }
            @supports (background: url(asked.png)) { c { cursor: url(font.ttf), auto } }"#,
        );
        let image = |url: &str| (ResourceKind::Image, url.to_owned());
        let font = |url: &str| (ResourceKind::Font, url.to_owned());
        assert_eq!(
            found,
            [
                image("plain.png"),
                image("quoted.png"),
                font("face"),
                font("face.png"),
                font("data:application/octet-stream;base64,AA)"),
                image("one.png"),
                image("two.png"),
                image("font.ttf"),
            ]
        );
    }

    #[test]
    fn unfinished_and_deeply_nested_sheets_end() {
        assert_eq!(
            stylesheet_urls("a { background: url(one.png), url(\"two.png\""),
            [
                (ResourceKind::Image, "one.png".to_owned()),
                (ResourceKind::Image, "two.png".to_owned()),
            ]
        );
        let deep = "a{".repeat(100_000) + "b: url(c.png)";
        assert!(stylesheet_urls(&deep).len() <= 1);
        assert!(stylesheet_urls(&"(".repeat(100_000)).is_empty());
    }
}
