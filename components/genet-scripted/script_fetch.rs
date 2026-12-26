use genet_host_api::{
    Destination, PageContext, ResourceFetchResponse, ResourceFetcher, ResourceRequest,
};
use url::Url;

pub(crate) fn response(
    fetcher: &dyn ResourceFetcher,
    page: Option<&PageContext>,
    request: &ResourceRequest,
) -> Option<ResourceFetchResponse> {
    let answer = fetcher.fetch_request(request);
    if answer.is_some() || fetcher.answers_requests() {
        return answer;
    }
    by_address(fetcher, page, request, assumed_type(request.destination)?)
}

fn assumed_type(destination: Destination) -> Option<&'static str> {
    match destination {
        Destination::Script | Destination::Worker => Some("text/javascript"),
        Destination::Json => Some("application/json"),
        Destination::Text => Some("text/plain"),
        _ => None,
    }
}

fn is_own(request: &ResourceRequest, url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| match url.scheme() {
        "http" | "https" => url.origin().ascii_serialization() == request.origin,
        _ => true,
    })
}

fn by_address(
    fetcher: &dyn ResourceFetcher,
    page: Option<&PageContext>,
    request: &ResourceRequest,
    assumed_type: &str,
) -> Option<ResourceFetchResponse> {
    let from_any_site = request.mode == "no-cors";
    let is_insecure = request.origin.starts_with("https:") && request.url.starts_with("http:");
    if is_insecure || !(from_any_site || is_own(request, &request.url)) {
        return None;
    }
    let mut found = match page {
        Some(page) => fetcher.fetch_for_page(&request.url, request.destination, page),
        None => fetcher.fetch_for(&request.url, request.destination),
    }?;
    let own = is_own(request, &found.final_url);
    if !own && !from_any_site {
        return None;
    }
    found
        .content_type
        .get_or_insert_with(|| assumed_type.to_owned());
    let mut response = ResourceFetchResponse::from_local_plain_get(found);
    if !own {
        response.response_type = "opaque".to_owned();
    }
    Some(response)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use genet_host_api::ResourceResponse;

    use super::*;

    #[derive(Default)]
    struct Host {
        answers_requests: bool,
        moved_to: Option<&'static str>,
        asked: RefCell<Vec<String>>,
    }

    impl ResourceFetcher for Host {
        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            self.asked.borrow_mut().push(url.to_owned());
            Some(b"run()".to_vec())
        }

        fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
            let bytes = self.fetch(url)?;
            Some(ResourceResponse::new(self.moved_to.unwrap_or(url), bytes))
        }

        fn fetch_request(&self, _request: &ResourceRequest) -> Option<ResourceFetchResponse> {
            None
        }

        fn answers_requests(&self) -> bool {
            self.answers_requests
        }
    }

    fn script(origin: &str, mode: &str, url: &str) -> ResourceRequest {
        ResourceRequest {
            origin: origin.to_owned(),
            mode: mode.to_owned(),
            destination: Destination::Script,
            ..ResourceRequest::plain_get(url)
        }
    }

    fn kind(host: &Host, request: &ResourceRequest) -> Option<String> {
        response(host, None, request).map(|response| response.response_type)
    }

    const SITE: &str = "https://page.test";
    const OWN: &str = "https://page.test/a.js";
    const OTHER: &str = "https://cdn.test/a.js";

    #[test]
    fn a_host_that_loads_by_address_serves_scripts() {
        let host = Host::default();
        let found = |mode, url| kind(&host, &script(SITE, mode, url));
        assert_eq!(found("cors", OWN).as_deref(), Some("basic"));
        assert_eq!(found("no-cors", OWN).as_deref(), Some("basic"));
        assert_eq!(found("no-cors", OTHER).as_deref(), Some("opaque"));
        assert_eq!(found("cors", OTHER), None);
        assert_eq!(found("no-cors", "http://cdn.test/a.js"), None);
        assert_eq!(*host.asked.borrow(), [OWN, OWN, OTHER]);
    }

    #[test]
    fn a_script_that_moved_to_another_site_is_judged_by_where_it_ended() {
        let host = Host {
            moved_to: Some(OTHER),
            ..Host::default()
        };
        assert_eq!(kind(&host, &script(SITE, "cors", OWN)), None);
        let classic = kind(&host, &script(SITE, "no-cors", OWN));
        assert_eq!(classic.as_deref(), Some("opaque"));
    }

    #[test]
    fn a_refusal_stands_when_the_host_answers_requests() {
        let host = Host {
            answers_requests: true,
            ..Host::default()
        };
        assert_eq!(kind(&host, &script(SITE, "no-cors", OWN)), None);
        assert!(host.asked.borrow().is_empty());
    }

    #[test]
    fn only_scripts_are_loaded_by_address() {
        let host = Host::default();
        let data = ResourceRequest {
            destination: Destination::Empty,
            ..script(SITE, "cors", OWN)
        };
        assert_eq!(kind(&host, &data), None);
        assert!(host.asked.borrow().is_empty());
    }

    #[test]
    fn files_and_data_types_are_assumed_when_the_host_states_none() {
        let host = Host::default();
        let file = script("null", "cors", "file:///pages/a.js");
        assert_eq!(kind(&host, &file).as_deref(), Some("basic"));
        for (destination, essence) in [
            (Destination::Script, "text/javascript"),
            (Destination::Json, "application/json"),
            (Destination::Text, "text/plain"),
        ] {
            let request = ResourceRequest {
                destination,
                ..script(SITE, "cors", OWN)
            };
            let found = response(&host, None, &request).expect("a response");
            assert_eq!(found.content_type.as_deref(), Some(essence));
        }
    }
}
