use std::time::Duration;

use super::lines;

const LARGEST: u64 = 1 << 31;

pub(crate) struct Directives(Vec<(String, Option<String>)>);

impl Directives {
    pub(crate) fn of(headers: &[(String, String)]) -> Self {
        let mut found: Vec<(String, Option<String>)> = Vec::new();
        for line in lines(headers, "cache-control") {
            for part in split(line) {
                let (name, value) = match part.split_once('=') {
                    Some((name, value)) => (name, Some(value.trim().trim_matches('"').to_owned())),
                    None => (part, None),
                };
                let name = name.trim().to_ascii_lowercase();
                if !name.is_empty() && !found.iter().any(|(held, _)| *held == name) {
                    found.push((name, value));
                }
            }
        }
        Self(found)
    }

    fn value(&self, name: &str) -> Option<Option<&str>> {
        self.0
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| value.as_deref())
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.value(name).is_some()
    }

    pub(crate) fn has_bare(&self, name: &str) -> bool {
        self.value(name)
            .is_some_and(|value| value.is_none_or(str::is_empty))
    }

    pub(crate) fn seconds(&self, name: &str) -> Option<Duration> {
        let value = self.value(name)?.unwrap_or_default();
        Some(Duration::from_secs(delta_seconds(value).unwrap_or(0)))
    }

    pub(crate) fn fields(&self, name: &str) -> impl Iterator<Item = &str> {
        self.value(name)
            .flatten()
            .into_iter()
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .filter(|field| !field.is_empty())
    }
}

pub(crate) fn delta_seconds(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(text.parse().unwrap_or(LARGEST).min(LARGEST))
}

fn split(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (at, letter) in line.char_indices() {
        match letter {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&line[start..at]);
                start = at + 1;
            },
            _ => {},
        }
    }
    parts.push(&line[start..]);
    parts
}
