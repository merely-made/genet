use super::{Fingerprint, StoredResponse, fingerprint, lines, members};

pub(super) const MOST_VARIANTS: usize = 4;

const ANYTHING: &str = "*";

pub(crate) struct Choice {
    pub(crate) stored: StoredResponse,
    pub(crate) matches: bool,
}

pub(crate) fn vary_of(
    headers: &[(String, String)],
    request: &[(String, String)],
) -> Vec<(String, Option<Fingerprint>)> {
    let mut names: Vec<String> = members(headers, "vary")
        .map(str::to_ascii_lowercase)
        .filter(|name| name != "accept-encoding")
        .collect();
    if names.iter().any(|name| name == ANYTHING) {
        return vec![(ANYTHING.to_owned(), None)];
    }
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .map(|name| {
            let sent = sent(request, &name);
            (name, sent)
        })
        .collect()
}

fn sent(request: &[(String, String)], name: &str) -> Option<Fingerprint> {
    lines(request, name).next()?;
    let value: Vec<&str> = members(request, name).collect();
    Some(fingerprint(value.join(",").as_bytes()))
}

fn matches(stored: &StoredResponse, request: &[(String, String)]) -> bool {
    stored
        .vary
        .iter()
        .all(|(name, held)| name != ANYTHING && *held == sent(request, name))
}

pub(crate) fn choose(stored: Vec<StoredResponse>, request: &[(String, String)]) -> Option<Choice> {
    let mut undecided = None;
    for stored in stored {
        if matches(&stored, request) {
            return Some(Choice {
                stored,
                matches: true,
            });
        }
        if undecided.is_none() && stored.vary.iter().any(|(name, _)| name == ANYTHING) {
            undecided = Some(Choice {
                stored,
                matches: false,
            });
        }
    }
    undecided
}

pub(super) fn add(variants: &mut Vec<StoredResponse>, new: StoredResponse) {
    variants.retain(|held| !new.vary.is_empty() && held.vary != new.vary);
    variants.insert(0, new);
    variants.truncate(MOST_VARIANTS);
}
