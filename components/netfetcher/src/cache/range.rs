use super::{StoredResponse, header};

pub(crate) fn part_of(
    stored: &StoredResponse,
    request: &[(String, String)],
) -> Option<StoredResponse> {
    let total = stored.body.len();
    let (start, end) = asked(header(request, "range")?, total)?;
    if stored.status != 200 {
        return None;
    }
    let mut part = stored.clone();
    part.status = 206;
    part.body = stored.body.slice(start..end);
    part.headers.retain(|(name, _)| {
        !["content-encoding", "content-length", "content-range"]
            .iter()
            .any(|held| name.eq_ignore_ascii_case(held))
    });
    part.headers.push((
        "content-range".to_owned(),
        format!("bytes {start}-{}/{total}", end - 1),
    ));
    part.headers
        .push(("content-length".to_owned(), (end - start).to_string()));
    Some(part)
}

fn asked(range: &str, total: usize) -> Option<(usize, usize)> {
    let (unit, span) = range.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") || span.contains(',') {
        return None;
    }
    let (first, last) = span.trim().split_once('-')?;
    let (first, last) = (first.trim(), last.trim());
    let (start, end) = match (first.is_empty(), last.is_empty()) {
        (true, true) => return None,
        (true, false) => (total.saturating_sub(last.parse().ok()?), total),
        (false, true) => (first.parse().ok()?, total),
        (false, false) => {
            let last: usize = last.parse().ok()?;
            (first.parse().ok()?, last.saturating_add(1).min(total))
        },
    };
    (start < end).then_some((start, end))
}
