use url::Url;

const LONGEST: usize = 4096;

pub fn shown(referrer: &Url, target: &Url, policy: &str) -> Option<String> {
    if !matches!(referrer.scheme(), "http" | "https") {
        return None;
    }
    let is_own = referrer.origin() == target.origin();
    let is_downgrade = is_secure(referrer) && !is_secure(target);
    let origin = || format!("{}/", referrer.origin().ascii_serialization());
    let full = || {
        let whole = without_secrets(referrer);
        if whole.len() > LONGEST {
            origin()
        } else {
            whole
        }
    };
    match policy {
        "no-referrer" => None,
        "unsafe-url" => Some(full()),
        "no-referrer-when-downgrade" => (!is_downgrade).then(full),
        "origin" => Some(origin()),
        "same-origin" => is_own.then(full),
        "strict-origin" => (!is_downgrade).then(origin),
        "origin-when-cross-origin" => Some(if is_own { full() } else { origin() }),
        _ if is_own => Some(full()),
        _ => (!is_downgrade).then(origin),
    }
}

fn is_secure(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "wss")
}

fn without_secrets(url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.into()
}
