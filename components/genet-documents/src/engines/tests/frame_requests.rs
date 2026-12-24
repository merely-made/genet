use genet_host_api::{Destination, PageContext, ResourceFetchResponse, ResourceRequest};

use super::*;

#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<ResourceRequest>>>);

impl ResourceFetcher for Asked {
    fn fetch(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_request(&self, _: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }

    fn fetch_for_page(
        &self,
        url: &str,
        destination: Destination,
        page: &PageContext,
    ) -> Option<ResourceResponse> {
        self.0.lock().unwrap().push(page.request(url, destination));
        (url == "https://frame.test/")
            .then(|| ResourceResponse::new(url, b"<img src=framed.png>".to_vec()))
    }
}

#[test]
fn a_page_says_what_it_asks_for() {
    let asked = Asked::default();
    let request = SessionSpawnRequest::new("https://site.test/article").with_body(
        "<link rel=stylesheet href=look.css>\
         <style>@font-face { font-family: Own; src: url(own.woff2) }</style>\
         <img src=picture.png><iframe src='https://frame.test/'></iframe>",
    );
    LiverySessionEngine::new(asked.clone())
        .spawn(&request)
        .expect("livery session spawns");
    let asked = asked.0.lock().unwrap();
    for (url, destination, mode) in [
        ("https://site.test/look.css", Destination::Style, "no-cors"),
        ("https://site.test/own.woff2", Destination::Font, "cors"),
        (
            "https://site.test/picture.png",
            Destination::Image,
            "no-cors",
        ),
        ("https://frame.test/", Destination::Iframe, "navigate"),
        (
            "https://frame.test/framed.png",
            Destination::Image,
            "no-cors",
        ),
    ] {
        let request = asked.iter().find(|request| request.url == url);
        let request = request.unwrap_or_else(|| panic!("{url} was not asked for"));
        assert_eq!(request.destination, destination, "{url}");
        assert_eq!(request.mode, mode, "{url}");
    }
}

#[test]
fn a_frames_picture_is_asked_for_as_the_frame() {
    let asked = Asked::default();
    let page = "https://site.test/article";
    let request = SessionSpawnRequest::new(page).with_body(
        "<meta name=referrer content=origin><img src=top.png>\
         <iframe srcdoc='<img src=embedded.png>'></iframe>\
         <iframe srcdoc='<meta name=referrer content=unsafe-url><img src=own.png>'></iframe>\
         <iframe sandbox srcdoc='<img src=sandboxed.png>'></iframe>\
         <iframe sandbox=allow-same-origin srcdoc='<img src=trusted.png>'></iframe>\
         <iframe src='https://frame.test/'></iframe>",
    );
    LiverySessionEngine::new(asked.clone())
        .spawn(&request)
        .expect("livery session spawns");
    let asked = asked.0.lock().unwrap();
    for (url, origin, referrer, policy) in [
        ("https://site.test/top.png", page, page, "origin"),
        ("https://frame.test/", page, page, "origin"),
        ("https://site.test/embedded.png", page, page, "origin"),
        ("https://site.test/own.png", page, page, "unsafe-url"),
        ("https://site.test/sandboxed.png", "null", "", "origin"),
        ("https://site.test/trusted.png", page, page, "origin"),
        (
            "https://frame.test/framed.png",
            "https://frame.test/",
            "https://frame.test/",
            "",
        ),
    ] {
        let request = asked.iter().find(|request| request.url == url);
        let request = request.unwrap_or_else(|| panic!("{url} was not asked for"));
        assert_eq!(request.origin, origin, "{url}");
        assert_eq!(request.referrer, referrer, "{url}");
        assert_eq!(request.referrer_policy, policy, "{url}");
        assert_eq!(request.visited_page.as_deref(), Some(page), "{url}");
    }
}
