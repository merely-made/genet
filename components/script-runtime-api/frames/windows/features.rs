use std::collections::BTreeMap;

use genet_host_api::WindowPlace;

#[derive(Default)]
pub(crate) struct Features {
    pub(crate) noopener: bool,
    pub(crate) noreferrer: bool,
    pub(crate) popup: bool,
    pub(crate) place: WindowPlace,
}

fn integer(s: &str) -> Option<i32> {
    let n = s.strip_prefix(['+', '-']).unwrap_or(s);
    let count = n.bytes().take_while(u8::is_ascii_digit).count();
    s[..s.len() - n.len() + count].parse().ok()
}

fn enabled(s: &str) -> bool {
    matches!(s, "" | "yes" | "true") || integer(s).is_some_and(|i| i != 0)
}

fn whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0c')
}

fn separator(c: char) -> bool {
    c == '=' || whitespace(c)
}

impl Features {
    pub(crate) fn link(target: &str, rel: Option<&str>) -> Self {
        let has = |name| {
            rel.unwrap_or_default()
                .split_ascii_whitespace()
                .any(|item| item.eq_ignore_ascii_case(name))
        };
        let noreferrer = has("noreferrer");
        let noopener = noreferrer
            || has("noopener")
            || target.eq_ignore_ascii_case("_blank") && !has("opener");
        Self {
            noopener,
            noreferrer,
            ..Self::default()
        }
    }

    pub(super) fn parse(input: &str) -> Self {
        let input = input.to_ascii_lowercase();
        let mut pairs = BTreeMap::new();
        for field in input.split(',') {
            let mut rest = field.trim_start_matches(separator);
            while !rest.is_empty() {
                let end = rest.find(separator).unwrap_or(rest.len());
                let name = match &rest[..end] {
                    "screenx" => "left",
                    "screeny" => "top",
                    "innerwidth" => "width",
                    "innerheight" => "height",
                    other => other,
                };
                rest = rest[end..].trim_start_matches(whitespace);
                let mut value = "";
                if rest.starts_with('=') {
                    rest = rest.trim_start_matches(separator);
                    let end = rest.find(separator).unwrap_or(rest.len());
                    value = &rest[..end];
                    rest = rest[end..].trim_start_matches(separator);
                }
                pairs.insert(name, value);
            }
        }
        let noreferrer = pairs.remove("noreferrer").is_some_and(enabled);
        let noopener = pairs.remove("noopener").is_some_and(enabled) || noreferrer;
        let set = |key, default| pairs.get(key).map_or(default, |value| enabled(value));
        let popup = pairs.get("popup").map_or_else(
            || {
                !pairs.is_empty()
                    && ((!set("location", false) && !set("toolbar", false))
                        || !set("menubar", false)
                        || !set("resizable", true)
                        || !set("scrollbars", false)
                        || !set("status", false))
            },
            |v| enabled(v),
        );
        let number = |key| pairs.get(key).and_then(|s| integer(s));
        let place = WindowPlace {
            left: number("left"),
            top: number("top"),
            width: number("width"),
            height: number("height"),
        };
        Self {
            noopener,
            noreferrer,
            popup,
            place,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_flags_do_not_request_popup_chrome() {
        let flags = Features::parse("NOOPENER=no, noreferrer=yes");
        assert!(flags.noopener && flags.noreferrer && !flags.popup);
        assert!(!Features::parse("noopener=0").noopener);
        assert!(!Features::parse("toolbar menubar scrollbars status").popup);
        assert!(Features::parse("left=3").popup);
    }

    #[test]
    fn repeated_features_and_aliases_replace_previous_values() {
        let flags = Features::parse("left=4, ScreenX = -5,innerWidth=8px,popup=1 popup=0");
        assert_eq!(flags.place.left, Some(-5));
        assert_eq!(flags.place.width, Some(8));
        assert!(!flags.popup);
    }
}
