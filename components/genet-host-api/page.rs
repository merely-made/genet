use std::sync::Arc;

use crate::{
    Destination, DocumentFetchKind, DocumentFetchResult, ResourceFetchResponse, ResourceFetchSink,
    ResourceFetchStream, ResourceFetcher, ResourceRequest, ResourceResponse,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageContext {
    url: String,
    visited_page: String,
    referrer_policy: String,
    origin: String,
    referrer: String,
}

impl PageContext {
    pub fn visited(url: impl Into<String>) -> Self {
        let url = url.into();
        Self::at(url.clone(), url)
    }

    pub fn frame(&self, url: impl Into<String>) -> Self {
        Self::at(url.into(), self.visited_page.clone())
    }

    fn at(url: String, visited_page: String) -> Self {
        let is_web = has_scheme(&url, "https://") || has_scheme(&url, "http://");
        Self {
            origin: url.clone(),
            referrer: if is_web { url.clone() } else { String::new() },
            url,
            visited_page,
            referrer_policy: String::new(),
        }
    }

    pub fn asking_as(mut self, origin: impl Into<String>, referrer: impl Into<String>) -> Self {
        self.origin = origin.into();
        self.referrer = referrer.into();
        self
    }

    pub fn sandboxed(self) -> Self {
        self.asking_as("null", "")
    }

    pub fn with_referrer_policy(mut self, policy: impl Into<String>) -> Self {
        self.referrer_policy = policy.into();
        self
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn visited_page(&self) -> &str {
        &self.visited_page
    }

    pub fn referrer_policy(&self) -> &str {
        &self.referrer_policy
    }

    pub fn request(&self, url: impl Into<String>, destination: Destination) -> ResourceRequest {
        let (mode, credentials) = match destination {
            Destination::Document | Destination::Iframe => ("navigate", "include"),
            Destination::Font => ("cors", "same-origin"),
            _ => ("no-cors", "include"),
        };
        ResourceRequest {
            mode: mode.into(),
            credentials: credentials.into(),
            referrer: self.referrer.clone(),
            referrer_policy: self.referrer_policy.clone(),
            origin: self.origin.clone(),
            destination,
            ..self.place(ResourceRequest::plain_get(url))
        }
    }

    pub fn place(&self, mut request: ResourceRequest) -> ResourceRequest {
        request
            .visited_page
            .get_or_insert_with(|| self.visited_page.clone());
        request
    }
}

fn has_scheme(url: &str, scheme: &str) -> bool {
    url.get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

pub struct PageFetcher<'a, F: ?Sized> {
    inner: &'a F,
    page: PageContext,
}

impl<'a, F: ResourceFetcher + ?Sized> PageFetcher<'a, F> {
    pub fn new(inner: &'a F, page: PageContext) -> Self {
        Self { inner, page }
    }

    pub fn page(&self) -> &PageContext {
        &self.page
    }

    pub fn for_page(&self, page: PageContext) -> Self {
        Self::new(self.inner, page)
    }
}

impl<F: ResourceFetcher + ?Sized> ResourceFetcher for PageFetcher<'_, F> {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.fetch_response(url).map(|response| response.bytes)
    }

    fn max_concurrent_fetches(&self) -> usize {
        self.inner.max_concurrent_fetches()
    }

    fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        self.inner.fetch_request(&self.page.place(request.clone()))
    }

    fn start_streaming_fetch(
        &self,
        request: &ResourceRequest,
        deliver: ResourceFetchSink,
    ) -> Option<Arc<dyn ResourceFetchStream>> {
        self.inner
            .start_streaming_fetch(&self.page.place(request.clone()), deliver)
    }

    fn fetch_document(
        &self,
        request: &ResourceRequest,
        kind: DocumentFetchKind,
    ) -> DocumentFetchResult {
        self.inner
            .fetch_document(&self.page.place(request.clone()), kind)
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        self.fetch_for(url, Destination::Empty)
    }

    fn fetch_for(&self, url: &str, destination: Destination) -> Option<ResourceResponse> {
        self.inner.fetch_for_page(url, destination, &self.page)
    }

    fn fetch_for_page(
        &self,
        url: &str,
        destination: Destination,
        page: &PageContext,
    ) -> Option<ResourceResponse> {
        self.inner.fetch_for_page(url, destination, page)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct Asked {
        pages: RefCell<Vec<(String, Destination, PageContext)>>,
        requests: RefCell<Vec<ResourceRequest>>,
    }

    impl ResourceFetcher for Asked {
        fn fetch(&self, _: &str) -> Option<Vec<u8>> {
            None
        }

        fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse> {
            self.requests.borrow_mut().push(request.clone());
            None
        }

        fn fetch_document(
            &self,
            request: &ResourceRequest,
            _: DocumentFetchKind,
        ) -> DocumentFetchResult {
            self.requests.borrow_mut().push(request.clone());
            DocumentFetchResult::Failed
        }

        fn fetch_for_page(
            &self,
            url: &str,
            destination: Destination,
            page: &PageContext,
        ) -> Option<ResourceResponse> {
            let mut pages = self.pages.borrow_mut();
            pages.push((url.into(), destination, page.clone()));
            Some(ResourceResponse::new(url, b"found".to_vec()))
        }
    }

    #[test]
    fn a_page_asks_as_itself() {
        let page =
            PageContext::visited("https://site.test/article").with_referrer_policy("strict-origin");
        let request = page.request("https://images.test/a.png", Destination::Image);
        assert_eq!(request.url, "https://images.test/a.png");
        assert_eq!(request.destination, Destination::Image);
        assert_eq!(request.mode, "no-cors");
        assert_eq!(request.credentials, "include");
        assert_eq!(request.referrer, "https://site.test/article");
        assert_eq!(request.referrer_policy, "strict-origin");
        assert_eq!(request.origin, "https://site.test/article");
        assert_eq!(
            request.visited_page.as_deref(),
            Some("https://site.test/article")
        );
        assert!(!request.upgrade_insecure_requests);
    }

    #[test]
    fn a_page_reads_fonts_across_origins_and_opens_frames_as_documents() {
        let page = PageContext::visited("https://site.test/article");
        for (destination, mode, credentials) in [
            (Destination::Style, "no-cors", "include"),
            (Destination::Font, "cors", "same-origin"),
            (Destination::Iframe, "navigate", "include"),
        ] {
            let request = page.request("https://other.test/a", destination);
            assert_eq!(request.destination, destination);
            assert_eq!(request.mode, mode);
            assert_eq!(request.credentials, credentials);
            assert_eq!(request.origin, "https://site.test/article");
        }
    }

    #[test]
    fn a_frame_asks_as_itself_for_the_page_being_visited() {
        let page =
            PageContext::visited("https://site.test/article").with_referrer_policy("no-referrer");
        let frame = page.frame("https://frame.test/inner");
        let request = frame.request("https://images.test/a.png", Destination::Image);
        assert_eq!(request.referrer, "https://frame.test/inner");
        assert_eq!(request.origin, "https://frame.test/inner");
        assert_eq!(
            request.visited_page.as_deref(),
            Some("https://site.test/article")
        );
        assert_eq!(request.referrer_policy, "");
    }

    #[test]
    fn a_sandboxed_frame_shows_neither_its_origin_nor_its_address() {
        let page = PageContext::visited("https://site.test/article");
        let frame = page.frame(page.url()).sandboxed();
        let request = frame.request("https://images.test/a.png", Destination::Image);
        assert_eq!(request.origin, "null");
        assert_eq!(request.referrer, "");
        assert_eq!(request.visited_page.as_deref(), Some(page.url()));
        assert_eq!(frame.url(), page.url());
    }

    #[test]
    fn a_page_from_elsewhere_names_no_referrer_and_is_still_another_origin() {
        for url in ["file:///home/me/notes.html", "gemini://capsule.test/", ""] {
            let page = PageContext::visited(url);
            let request = page.request("https://images.test/a.png", Destination::Image);
            assert_eq!(request.referrer, "");
            assert_eq!(request.origin, url);
        }
        let shouted = PageContext::visited("HTTPS://site.test/");
        let shouted = shouted.request("https://site.test/a", Destination::Image);
        assert_eq!(shouted.referrer, "HTTPS://site.test/");
    }

    #[test]
    fn a_page_fetcher_names_the_page_for_every_kind_of_request() {
        let asked = Asked::default();
        let page = PageContext::visited("https://site.test/article");
        let fetcher = PageFetcher::new(&asked, page.clone());
        assert_eq!(
            fetcher.fetch("https://site.test/a"),
            Some(b"found".to_vec())
        );
        let style = fetcher.fetch_for("https://site.test/b", Destination::Style);
        assert!(style.is_some());
        let frame = page.frame("https://frame.test/");
        let image = fetcher.fetch_for_page("https://site.test/c", Destination::Image, &frame);
        assert!(image.is_some());
        let asked_for = |url: &str, destination, page: &PageContext| {
            (url.to_owned(), destination, page.clone())
        };
        assert_eq!(
            *asked.pages.borrow(),
            [
                asked_for("https://site.test/a", Destination::Empty, &page),
                asked_for("https://site.test/b", Destination::Style, &page),
                asked_for("https://site.test/c", Destination::Image, &frame),
            ]
        );
        let plain = ResourceRequest::plain_get("https://site.test/d");
        fetcher.fetch_request(&plain);
        fetcher.fetch_document(&plain, DocumentFetchKind::Iframe);
        let mut own = plain.clone();
        own.origin = "null".into();
        own.visited_page = Some("https://other.test/".into());
        fetcher.fetch_request(&own);
        let asked = asked.requests.borrow();
        for request in &asked[..2] {
            assert_eq!(request.origin, "");
            assert_eq!(request.visited_page.as_deref(), Some(page.visited_page()));
        }
        assert_eq!(asked[2], own);
    }

    #[test]
    fn a_fetcher_that_knows_no_pages_answers_as_before() {
        struct Plain;
        impl ResourceFetcher for Plain {
            fn fetch(&self, url: &str) -> Option<Vec<u8>> {
                Some(url.as_bytes().to_vec())
            }

            fn fetch_request(&self, _: &ResourceRequest) -> Option<ResourceFetchResponse> {
                None
            }
        }
        let fetcher = PageFetcher::new(&Plain, PageContext::visited("https://site.test/"));
        assert_eq!(
            fetcher.fetch("https://site.test/a"),
            Some(b"https://site.test/a".to_vec())
        );
    }
}
