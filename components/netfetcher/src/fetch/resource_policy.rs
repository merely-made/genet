use url::{Origin, Url};

use crate::Request;
use crate::cache::lines;
use crate::request::RequestMode;

use super::mixed_content::is_same_site;

pub(super) fn blocks(request: &Request, url: &Url, headers: &[(String, String)]) -> bool {
    let (RequestMode::NoCors, Some(asker)) = (request.mode, &request.origin) else {
        return false;
    };
    let mut stated = lines(headers, "cross-origin-resource-policy").map(str::trim);
    match (stated.next(), stated.next()) {
        (Some("same-origin"), None) => *asker != url.origin(),
        (Some("same-site"), None) => {
            let asks_securely = matches!(asker, Origin::Tuple(scheme, ..) if scheme == "https");
            !is_same_site(Some(asker), url) || (url.scheme() == "https" && !asks_securely)
        },
        _ => false,
    }
}
