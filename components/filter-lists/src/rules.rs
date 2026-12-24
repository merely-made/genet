use std::net::IpAddr;
use std::time::Duration;

use adblock::Engine;
use adblock::blocker::BlockerResult;
use adblock::lists::{
    ExpiresInterval, FilterListMetadata, FilterSet, ParseOptions, RuleTypes, read_list_metadata,
};
use adblock::request::Request;

use crate::directives;

const HOUR: u64 = 60 * 60;
const PAGES_TOO: &str = "$all,all";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Purpose {
    Content,
    Badware,
}

#[derive(Clone, Debug)]
pub struct ListText {
    pub name: String,
    pub text: String,
    pub purpose: Purpose,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListFacts {
    pub title: Option<String>,
    pub homepage: Option<String>,
    pub expires: Option<Duration>,
    pub rules: usize,
    pub hiding_rules: usize,
    pub unread_rules: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub rule: String,
    pub list: Option<String>,
    pub purpose: Purpose,
}

pub(crate) enum Judged {
    Pass,
    Block(Hit),
    Rewrite(String),
}

#[derive(Default)]
pub struct Rules {
    content: Option<Group>,
    badware: Option<Group>,
}

struct Group {
    engine: Engine,
    names: Vec<String>,
    purpose: Purpose,
}

pub fn facts(text: &str) -> ListFacts {
    let FilterListMetadata {
        title,
        homepage,
        expires,
        ..
    } = read_list_metadata(text.trim_start_matches('\u{feff}'));
    let hours = expires.map(|expires| match expires {
        ExpiresInterval::Hours(hours) => u64::from(hours),
        ExpiresInterval::Days(days) => u64::from(days) * 24,
    });
    ListFacts {
        title,
        homepage,
        expires: hours.map(|hours| Duration::from_secs(hours * HOUR)),
        ..ListFacts::default()
    }
}

impl Rules {
    pub fn compile(lists: &[ListText]) -> (Self, Vec<ListFacts>) {
        let mut found: Vec<ListFacts> = lists.iter().map(|list| facts(&list.text)).collect();
        let rules = Self {
            content: Group::compile(lists, Purpose::Content, &mut found),
            badware: Group::compile(lists, Purpose::Badware, &mut found),
        };
        (rules, found)
    }

    pub(crate) fn judge(&self, purpose: Purpose, request: &Request) -> Judged {
        let group = match purpose {
            Purpose::Content => &self.content,
            Purpose::Badware => &self.badware,
        };
        group
            .as_ref()
            .map_or(Judged::Pass, |group| group.judge(request))
    }
}

impl Group {
    fn compile(lists: &[ListText], purpose: Purpose, found: &mut [ListFacts]) -> Option<Self> {
        let mut set = FilterSet::new(true);
        let mut names = Vec::new();
        let mut own = Vec::new();
        for (list, facts) in lists.iter().zip(found) {
            if list.purpose != purpose {
                continue;
            }
            let (rules, hiding_rules) = network_rules(&list.text, purpose);
            facts.hiding_rules = hiding_rules;
            set.add_filter_list(
                rules,
                ParseOptions {
                    rule_types: RuleTypes::NetworkOnly,
                    ..ParseOptions::default()
                },
            );
            names.push(list.name.clone());
            own.push(facts);
        }
        if names.is_empty() {
            return None;
        }
        let engine = Engine::new_with_filter_set(set);
        for (facts, source) in own.into_iter().zip(engine.get_debug_info().source_info) {
            facts.rules = source.network_filter_count as usize;
            facts.unread_rules = source.parse_error as usize;
        }
        Some(Self {
            engine,
            names,
            purpose,
        })
    }

    fn judge(&self, request: &Request) -> Judged {
        let result = self.engine.check_network_request(request);
        if result.should_block() {
            return Judged::Block(self.hit(result));
        }
        result.rewritten_url.map_or(Judged::Pass, Judged::Rewrite)
    }

    fn hit(&self, result: BlockerResult) -> Hit {
        let rule = result.filter.unwrap_or_default();
        let list = rule
            .source_location
            .and_then(|place| self.names.get(place.source_index as usize));
        let line = rule.raw_line.unwrap_or_default();
        Hit {
            rule: line.strip_suffix(PAGES_TOO).unwrap_or(&line).to_owned(),
            list: list.cloned(),
            purpose: self.purpose,
        }
    }
}

fn network_rules(text: &str, purpose: Purpose) -> (String, usize) {
    let mut rules = String::with_capacity(text.len());
    let mut hiding_rules = 0;
    for line in directives::lines_in_effect(text) {
        let line = line.trim();
        if is_comment(line) {
            continue;
        }
        if hides_elements(line) {
            hiding_rules += 1;
            continue;
        }
        push_rule(line, purpose, &mut rules);
    }
    (rules, hiding_rules)
}

fn is_comment(line: &str) -> bool {
    line.is_empty()
        || line.starts_with('!')
        || (line.starts_with('[') && line.ends_with(']'))
        || line
            .strip_prefix('#')
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn hides_elements(line: &str) -> bool {
    if line.starts_with('|') || line.starts_with("@@|") {
        return false;
    }
    line.split_once('#').is_some_and(|(_, rest)| {
        rest.trim_start_matches(['@', '?', '$', '%'])
            .starts_with('#')
    })
}

fn push_rule(line: &str, purpose: Purpose, rules: &mut String) {
    let words: Vec<&str> = line
        .split(" #")
        .next()
        .unwrap_or(line)
        .split_whitespace()
        .collect();
    let hosts = match words.as_slice() {
        [host] if is_host(host) => &words[..],
        [address, hosts @ ..] if !hosts.is_empty() && address.parse::<IpAddr>().is_ok() => hosts,
        _ => {
            let pages_too = purpose == Purpose::Badware && names_no_kind(line);
            if pages_too && is_address(line) {
                rules.push('|');
            }
            rules.push_str(line);
            if pages_too {
                rules.push_str(PAGES_TOO);
            }
            rules.push('\n');
            return;
        },
    };
    for host in hosts.iter().filter(|host| is_host(host)) {
        rules.push_str("||");
        rules.push_str(host);
        rules.push_str("^\n");
    }
}

fn names_no_kind(line: &str) -> bool {
    let expression = line.len() > 1 && line.starts_with('/') && line.ends_with('/');
    let whole_host = line
        .strip_prefix("||")
        .and_then(|rest| rest.strip_suffix('^'))
        .is_some_and(is_host);
    !line.starts_with("@@") && !whole_host && (expression || !line.contains('$'))
}

fn is_address(line: &str) -> bool {
    line.starts_with("https://") || line.starts_with("http://")
}

fn is_host(word: &str) -> bool {
    word.contains('.')
        && !word.starts_with(['.', '-'])
        && !word.ends_with(['.', '-'])
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lines_about_requests_reach_the_matcher() {
        let text = "[Adblock Plus 2.0]\n! Title: A\n\n||ads.example^$third-party\n\
            # a remark\n#\nnews.example##.ad\nnews.example#@#.ad\nnews.example#$?#.ad { x }\n\
            @@||ads.example/ok#x\n/banner/*/img^\n0.0.0.0 one.example two.example # why\n\
            127.0.0.1 localhost\nthree.example\n-ad-\n";
        let (rules, hiding) = network_rules(text, Purpose::Content);
        assert_eq!(hiding, 3);
        assert_eq!(
            rules,
            "||ads.example^$third-party\n@@||ads.example/ok#x\n/banner/*/img^\n\
             ||one.example^\n||two.example^\n||three.example^\n-ad-\n"
        );
    }

    #[test]
    fn rules_of_a_dangerous_list_that_name_no_kind_reach_pages_too() {
        let text = "||evil.example^\n||evil.example/get\nhttps://bad.example/a.html\n\
            /trap[0-9]+$/\n||ads.example/x$script\n@@||good.example/get\nworse.example\n";
        let (rules, _) = network_rules(text, Purpose::Badware);
        assert_eq!(
            rules,
            "||evil.example^\n||evil.example/get$all,all\n|https://bad.example/a.html$all,all\n\
             /trap[0-9]+$/$all,all\n||ads.example/x$script\n@@||good.example/get\n\
             ||worse.example^\n"
        );
    }

    #[test]
    fn a_list_states_its_name_and_how_long_it_lasts() {
        let text = "\u{feff}! Title: Bad hosts\n! Homepage: https://lists.example/\n\
            ! Expires: 12 hours (update frequency)\n||evil.example^\n! Title: Other\n";
        let read = facts(text);
        assert_eq!(read.title.as_deref(), Some("Bad hosts"));
        assert_eq!(read.homepage.as_deref(), Some("https://lists.example/"));
        assert_eq!(read.expires, Some(Duration::from_secs(12 * HOUR)));
        assert_eq!(
            facts("! Expires: 5 days").expires.unwrap().as_secs(),
            432_000
        );
        assert_eq!(facts("||evil.example^"), ListFacts::default());
    }

    #[test]
    fn compiling_counts_the_rules_of_each_list() {
        let list = |name: &str, text: &str, purpose| ListText {
            name: name.to_owned(),
            text: text.to_owned(),
            purpose,
        };
        let (_, found) = Rules::compile(&[
            list(
                "a",
                "||a.example^\n||b.example^\nx.example##.ad\n",
                Purpose::Content,
            ),
            list(
                "b",
                "! Title: B\n||c.example^$no-such-option\n",
                Purpose::Badware,
            ),
            list("c", "||d.example^\n", Purpose::Content),
        ]);
        let counts: Vec<_> = found
            .iter()
            .map(|facts| (facts.rules, facts.hiding_rules, facts.unread_rules))
            .collect();
        assert_eq!(counts, [(2, 1, 0), (0, 0, 1), (1, 0, 0)]);
        assert_eq!(found[1].title.as_deref(), Some("B"));
    }
}
