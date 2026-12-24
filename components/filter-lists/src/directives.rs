use std::iter::Peekable;

use url::Url;

const TRUE: &[&str] = &["cap_user_stylesheet", "ext_ublock", "true"];
const FALSE: &[&str] = &[
    "cap_html_filtering",
    "cap_ipaddress",
    "env_chromium",
    "env_edge",
    "env_firefox",
    "env_mobile",
    "env_mv3",
    "env_safari",
    "ext_abp",
    "ext_devbuild",
    "ext_ubol",
    "false",
];
const LONGEST_CONDITION: usize = 256;
const INCLUDE: &str = "!#include ";

struct Block {
    holds: Option<bool>,
    otherwise: bool,
}

impl Block {
    fn is_read(&self) -> bool {
        self.holds != Some(self.otherwise)
    }
}

pub(crate) fn lines_in_effect(text: &str) -> impl Iterator<Item = &str> {
    let mut blocks: Vec<Block> = Vec::new();
    text.lines().filter(move |line| {
        let is_read = blocks.iter().all(Block::is_read);
        let Some(directive) = line.trim_start().strip_prefix("!#") else {
            return is_read;
        };
        let end = directive
            .find(|letter: char| !letter.is_ascii_alphabetic())
            .unwrap_or(directive.len());
        let (word, condition) = directive.split_at(end);
        match word {
            "if" => blocks.push(Block {
                holds: holds(condition),
                otherwise: false,
            }),
            "else" => {
                if let Some(block) = blocks.last_mut() {
                    block.otherwise = true;
                }
            },
            "endif" => {
                blocks.pop();
            },
            "include" => return is_read,
            _ => {},
        }
        false
    })
}

pub fn included(text: &str) -> Vec<&str> {
    lines_in_effect(text).filter_map(include_of).collect()
}

pub fn including(text: &str, read: impl Fn(&str) -> Option<String>) -> String {
    let mut whole = String::with_capacity(text.len());
    for line in text.lines() {
        match include_of(line).and_then(&read) {
            Some(sublist) => whole.push_str(sublist.trim_end()),
            None => whole.push_str(line),
        }
        whole.push('\n');
    }
    whole
}

pub fn place_beside(list: &Url, name: &str) -> Option<Url> {
    let folder = list.join(".").ok()?;
    let place = folder.join(name).ok()?;
    place.as_str().starts_with(folder.as_str()).then_some(place)
}

fn include_of(line: &str) -> Option<&str> {
    line.trim().strip_prefix(INCLUDE).map(str::trim)
}

fn holds(condition: &str) -> Option<bool> {
    if condition.len() > LONGEST_CONDITION {
        return None;
    }
    let mut words = words(condition).peekable();
    let held = any(&mut words);
    words.next().is_none().then_some(held)?
}

fn words(condition: &str) -> impl Iterator<Item = &str> {
    let mut rest = condition;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        let first = rest.chars().next()?;
        let end = match first {
            '(' | ')' | '!' => Some(1),
            '&' | '|' => rest.find(|letter| letter != first),
            _ => rest.find(|letter: char| letter.is_whitespace() || "()!&|".contains(letter)),
        };
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        Some(word)
    })
}

fn any<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<bool> {
    let mut held = all(words);
    while words.next_if_eq(&"||").is_some() {
        held = or(held, all(words));
    }
    held
}

fn all<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<bool> {
    let mut held = one(words);
    while words.next_if_eq(&"&&").is_some() {
        held = not(or(not(held), not(one(words))));
    }
    held
}

fn one<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<bool> {
    match words.next()? {
        "!" => not(one(words)),
        "(" => {
            let held = any(words);
            words.next_if_eq(&")").and(held)
        },
        word if TRUE.contains(&word) => Some(true),
        word if FALSE.contains(&word) || word.starts_with("adguard") => Some(false),
        _ => None,
    }
}

fn or(one: Option<bool>, other: Option<bool>) -> Option<bool> {
    match (one, other) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

fn not(held: Option<bool>) -> Option<bool> {
    held.map(|held| !held)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<&str> {
        lines_in_effect(text).collect()
    }

    #[test]
    fn conditions_choose_the_lines() {
        for (condition, holds_it) in [
            ("ext_ublock", Some(true)),
            ("!ext_ublock", Some(false)),
            ("env_firefox", Some(false)),
            ("(ext_ublock && !env_mobile)", Some(true)),
            ("ext_ublock && env_firefox || !env_safari", Some(true)),
            ("adguard_ext_chromium", Some(false)),
            ("env_of_the_future", None),
            ("env_of_the_future && false", Some(false)),
            ("env_of_the_future || true", Some(true)),
            ("ext_ublock ext_ublock", None),
            ("(ext_ublock", None),
            ("", None),
            ("&& true", None),
        ] {
            assert_eq!(holds(condition), holds_it, "{condition}");
        }
        assert_eq!(holds(&"(".repeat(100_000)), None);
        assert_eq!(holds(&"!".repeat(200)), None);
    }

    #[test]
    fn blocks_can_hold_blocks_and_have_two_sides() {
        let text = "a\n!#if env_firefox\nb\n!#if ext_ublock\nc\n!#endif\n!#else\nd\n!#endif\ne";
        assert_eq!(read(text), ["a", "d", "e"]);
        assert_eq!(read("!#if (ext_ublock)\na\n!#else\nb\n!#endif"), ["a"]);
        assert_eq!(read("!#if new_word\na\n!#else\nb\n!#endif"), ["a", "b"]);
        assert_eq!(read("!#endif\n!#else\na\n!#if false\nb"), ["a"]);
    }

    #[test]
    fn a_sublist_takes_the_place_of_its_line() {
        let text = "a\n!#include more/b.txt\n!#if false\n!#include c.txt\n!#endif\n";
        assert_eq!(included(text), ["more/b.txt"]);
        let whole = including(text, |name| {
            (name == "more/b.txt").then(|| "b\n".to_owned())
        });
        assert_eq!(whole, "a\nb\n!#if false\n!#include c.txt\n!#endif\n");
    }

    #[test]
    fn a_sublist_lies_beside_its_list_or_below() {
        let list = Url::parse("https://lists.example/filters/main.txt?v=1").unwrap();
        let place = |name| place_beside(&list, name).map(String::from);
        let beside = |rest| Some(format!("https://lists.example/filters/{rest}"));
        assert_eq!(place("more.txt"), beside("more.txt"));
        assert_eq!(place("deep/more.txt"), beside("deep/more.txt"));
        for outside in [
            "../more.txt",
            "deep/../../more.txt",
            "%2e%2e/more.txt",
            "/more.txt",
            "//other.example/filters/more.txt",
            "https://other.example/more.txt",
        ] {
            assert_eq!(place(outside), None, "{outside}");
        }
    }
}
