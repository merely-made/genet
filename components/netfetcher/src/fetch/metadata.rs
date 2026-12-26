use url::Url;

use crate::Request;
use crate::request::{Destination, RequestMode};
use crate::same_site::is_same_site;

use super::mixed_content::is_loopback;

pub(crate) fn is_trustworthy(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "wss") || is_loopback(url)
}

pub(crate) fn asker_site(origin: Option<&url::Origin>, asked: &[Url]) -> &'static str {
    let Some(origin) = origin else {
        return "none";
    };
    if asked.iter().all(|url| *origin == url.origin()) {
        "same-origin"
    } else if asked.iter().all(|url| is_same_site(origin, url)) {
        "same-site"
    } else {
        "cross-site"
    }
}

pub(super) fn metadata_headers(request: &Request, asked: &[Url]) -> Vec<(String, String)> {
    if !asked.last().is_some_and(is_trustworthy) {
        return Vec::new();
    }
    let navigates = request.mode == RequestMode::Navigate;
    let user = (navigates && request.user_activation).then_some(("sec-fetch-user", "?1"));
    [
        ("sec-fetch-site", asker_site(request.origin.as_ref(), asked)),
        ("sec-fetch-mode", mode(request.mode)),
        ("sec-fetch-dest", destination(request.destination)),
    ]
    .into_iter()
    .chain(user)
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect()
}

fn mode(mode: RequestMode) -> &'static str {
    match mode {
        RequestMode::Cors => "cors",
        RequestMode::SameOrigin => "same-origin",
        RequestMode::NoCors => "no-cors",
        RequestMode::Navigate => "navigate",
    }
}

fn destination(destination: Destination) -> &'static str {
    match destination {
        Destination::Empty => "empty",
        stated => stated.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    fn stated(request: &Request, asked: &[&str]) -> Vec<String> {
        let asked: Vec<Url> = asked.iter().map(|text| url(text)).collect();
        metadata_headers(request, &asked)
            .into_iter()
            .map(|(name, value)| format!("{}={value}", name.trim_start_matches("sec-fetch-")))
            .collect()
    }

    #[test]
    fn a_request_says_what_it_is_for_and_which_site_asks() {
        let mut opened = Request::get(url("https://site.test/"));
        opened.mode = RequestMode::Navigate;
        opened.destination = Destination::Document;
        opened.user_activation = true;
        let typed = ["site=none", "mode=navigate", "dest=document", "user=?1"];
        assert_eq!(stated(&opened, &["https://site.test/"]), typed);

        opened.origin = Some(url("https://other.test/").origin());
        opened.user_activation = false;
        let followed = ["site=cross-site", "mode=navigate", "dest=document"];
        assert_eq!(stated(&opened, &["https://site.test/"]), followed);

        let mut picture = Request::get(url("https://site.test/a.png"))
            .with_origin(url("https://site.test/").origin())
            .with_destination(Destination::Image);
        picture.mode = RequestMode::NoCors;
        picture.user_activation = true;
        let own = ["site=same-origin", "mode=no-cors", "dest=image"];
        assert_eq!(stated(&picture, &["https://site.test/a.png"]), own);
        assert!(stated(&picture, &["http://site.test/a.png"]).is_empty());
        assert_eq!(stated(&picture, &["http://localhost:8000/a.png"]).len(), 3);
    }

    #[test]
    fn every_address_on_the_way_counts() {
        let page = url("https://site.test/").origin();
        for (asked, site) in [
            (&["https://site.test/a"][..], "same-origin"),
            (
                &["https://www.site.test/a", "https://site.test/b"],
                "same-site",
            ),
            (
                &["https://other.test/a", "https://site.test/b"],
                "cross-site",
            ),
            (&["http://site.test/a", "https://site.test/b"], "cross-site"),
        ] {
            let asked: Vec<Url> = asked.iter().map(|text| url(text)).collect();
            assert_eq!(asker_site(Some(&page), &asked), site, "{asked:?}");
        }
        let hidden = url::Origin::new_opaque();
        let asked = [url("https://site.test/")];
        assert_eq!(asker_site(Some(&hidden), &asked), "cross-site");
        assert_eq!(asker_site(None, &asked), "none");
    }
}
