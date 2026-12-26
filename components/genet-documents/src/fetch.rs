pub use genet_host_api::ResourceFetchPolicy;
use std::sync::Arc;

use genet_host_api::{
    Destination, DocumentFetchKind, DocumentFetchResult, PageContext, ResourceFetchResponse,
    ResourceFetchSink, ResourceFetchStream, ResourceFetcher, ResourceRequest, ResourceResponse,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalFetcher;

#[derive(Clone, Debug)]
pub struct LocalFetcherWith<F> {
    fallback: F,
}

impl LocalFetcher {
    pub fn with_fallback<F: ResourceFetcher>(self, fallback: F) -> LocalFetcherWith<F> {
        LocalFetcherWith { fallback }
    }
}

fn is_local(url: &str) -> bool {
    if url.starts_with("data:") || url.starts_with("file://") {
        return true;
    }
    let Some((prefix, rest)) = url.split_once(':') else {
        return true;
    };
    let bytes = prefix.as_bytes();
    if bytes.len() == 1
        && bytes[0].is_ascii_alphabetic()
        && (rest.starts_with('/') || rest.starts_with('\\'))
    {
        return true;
    }
    !(bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')))
}

fn is_file(url: &str) -> bool {
    is_local(url) && !url.starts_with("data:")
}

fn page_may_read(url: &str, page: &PageContext) -> bool {
    !is_file(url) || (is_file(page.url()) && is_file(page.visited_page()))
}

fn asker_may_read(request: &ResourceRequest) -> bool {
    !is_file(&request.url)
        || (request.visited_page.as_deref().is_none_or(is_file) && is_file(&request.origin))
}

impl ResourceFetcher for LocalFetcher {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.fetch_response(url).map(|response| response.bytes)
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        is_local(url).then(|| fetch_local_response(url)).flatten()
    }

    fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        (is_local(&request.url) && request.is_plain_get() && asker_may_read(request))
            .then(|| fetch_local_response(&request.url))
            .flatten()
            .map(ResourceFetchResponse::from_local_plain_get)
    }

    fn fetch_for_page(
        &self,
        url: &str,
        _: Destination,
        page: &PageContext,
    ) -> Option<ResourceResponse> {
        page_may_read(url, page)
            .then(|| self.fetch_response(url))
            .flatten()
    }
}

impl<F: ResourceFetcher> ResourceFetcher for LocalFetcherWith<F> {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.fetch_response(url).map(|response| response.bytes)
    }

    fn max_concurrent_fetches(&self) -> usize {
        self.fallback.max_concurrent_fetches()
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        if is_local(url) {
            fetch_local_response(url)
        } else {
            self.fallback.fetch_response(url)
        }
    }

    fn fetch_document(
        &self,
        request: &ResourceRequest,
        kind: DocumentFetchKind,
    ) -> DocumentFetchResult {
        if is_local(&request.url) {
            DocumentFetchResult::Unsupported
        } else {
            self.fallback.fetch_document(request, kind)
        }
    }

    fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        if is_local(&request.url) {
            LocalFetcher.fetch_request(request)
        } else {
            self.fallback.fetch_request(request)
        }
    }

    fn start_streaming_fetch(
        &self,
        request: &ResourceRequest,
        deliver: ResourceFetchSink,
    ) -> Option<Arc<dyn ResourceFetchStream>> {
        if is_local(&request.url) {
            None
        } else {
            self.fallback.start_streaming_fetch(request, deliver)
        }
    }

    fn fetch_for(&self, url: &str, destination: Destination) -> Option<ResourceResponse> {
        if is_local(url) {
            fetch_local_response(url)
        } else {
            self.fallback.fetch_for(url, destination)
        }
    }

    fn fetch_for_page(
        &self,
        url: &str,
        destination: Destination,
        page: &PageContext,
    ) -> Option<ResourceResponse> {
        if is_local(url) {
            LocalFetcher.fetch_for_page(url, destination, page)
        } else {
            self.fallback.fetch_for_page(url, destination, page)
        }
    }

    fn answers_requests(&self) -> bool {
        self.fallback.answers_requests()
    }
}

fn fetch_local_response(url: &str) -> Option<ResourceResponse> {
    if url.starts_with("data:") {
        let parsed = data_url::DataUrl::process(url).ok()?;
        return parsed
            .decode_to_vec()
            .ok()
            .map(|(bytes, _fragment)| ResourceResponse::new(url, bytes));
    }
    if let Some(rest) = url.strip_prefix("file://") {
        let path = rest.split_once('?').map_or(rest, |(path, _)| path);
        return std::fs::read(file_url_to_path(path))
            .ok()
            .map(|bytes| ResourceResponse::new(url, bytes));
    }
    let path = url.split_once('?').map_or(url, |(path, _)| path);
    std::fs::read(path)
        .ok()
        .map(|bytes| ResourceResponse::new(url, bytes))
}

fn file_url_to_path(after_scheme: &str) -> String {
    let path = match after_scheme.split_once('/') {
        Some((auth, rest)) if auth.is_empty() || auth.eq_ignore_ascii_case("localhost") => {
            format!("/{rest}")
        },
        _ => after_scheme.to_string(),
    };
    #[cfg(windows)]
    if let Some(rest) = path.strip_prefix('/')
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return rest.to_string();
    }
    path
}

#[cfg(test)]
mod tests {
    use std::fs;

    use genet_host_api::{
        Destination, PageContext, ResourceFetcher, ResourceRequest, ResourceResponse,
    };

    use super::{LocalFetcher, is_local};

    #[test]
    fn only_a_page_from_this_computer_reads_its_files() {
        let file = std::env::temp_dir().join(format!(
            "genet-local-files-{}-picture.svg",
            std::process::id()
        ));
        fs::write(&file, b"picture").expect("write a picture");
        let path = file.display().to_string();
        let address = format!(
            "file:///{}",
            path.trim_start_matches('/').replace('\\', "/")
        );
        let here = PageContext::visited("file:///home/me/notes.html");
        let web = PageContext::visited("https://site.test/");
        let read = |url: &str, page: &PageContext| {
            LocalFetcher.fetch_for_page(url, Destination::Image, page)
        };
        for url in [&path, &address] {
            assert!(read(url, &here).is_some(), "{url}");
            assert!(read(url, &PageContext::visited("notes.html")).is_some());
            for page in [
                web.clone(),
                web.frame(address.clone()),
                here.frame("https://site.test/"),
                PageContext::visited("data:text/html,x"),
                PageContext::visited("gemini://capsule.test/"),
                PageContext::visited("about:blank"),
            ] {
                assert!(read(url, &page).is_none(), "{page:?}");
            }
            let plain = ResourceRequest::plain_get(url.clone());
            assert!(LocalFetcher.fetch_request(&plain).is_some());
            let asked = |origin: &str| {
                here.place(ResourceRequest {
                    origin: origin.into(),
                    ..plain.clone()
                })
            };
            for origin in ["file://", "null"] {
                assert!(LocalFetcher.fetch_request(&asked(origin)).is_some());
            }
            assert!(
                LocalFetcher
                    .fetch_request(&web.place(plain.clone()))
                    .is_none()
            );
            for origin in ["https://site.test", "gemini://capsule.test"] {
                assert!(LocalFetcher.fetch_request(&asked(origin)).is_none());
            }
        }
        assert!(read("data:,hello", &web).is_some());
        fs::remove_file(file).expect("remove the picture");
    }

    #[test]
    fn a_page_is_named_to_the_fetcher_behind_the_local_one() {
        struct Named;
        impl ResourceFetcher for Named {
            fn fetch(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
            fn fetch_request(
                &self,
                _: &ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }
            fn fetch_for_page(
                &self,
                url: &str,
                destination: Destination,
                page: &PageContext,
            ) -> Option<ResourceResponse> {
                let asked = format!("{destination:?} for {}", page.url());
                Some(ResourceResponse::new(url, asked.into_bytes()))
            }
        }
        let fetcher = LocalFetcher.with_fallback(Named);
        let web = PageContext::visited("https://site.test/");
        let asked = |url| fetcher.fetch_for_page(url, Destination::Image, &web);
        assert_eq!(
            asked("https://images.test/a.png").expect("asked").bytes,
            b"Image for https://site.test/"
        );
        assert!(asked("/no/such/file").is_none());
    }

    #[test]
    fn local_wrapper_preserves_document_fetch_outcomes() {
        use genet_host_api::{DocumentFetchKind, DocumentFetchResult, ResourceFetchResponse};
        struct Remote;
        impl ResourceFetcher for Remote {
            fn fetch(&self, _: &str) -> Option<Vec<u8>> {
                panic!("no byte fallback");
            }
            fn fetch_request(&self, _: &ResourceRequest) -> Option<ResourceFetchResponse> {
                panic!("no generic fallback");
            }
            fn fetch_document(
                &self,
                _: &ResourceRequest,
                _: DocumentFetchKind,
            ) -> DocumentFetchResult {
                DocumentFetchResult::Failed
            }
        }
        let fetcher = LocalFetcher.with_fallback(Remote);
        assert!(matches!(
            fetcher.fetch_document(
                &ResourceRequest::plain_get("https://site.test/child"),
                DocumentFetchKind::Iframe
            ),
            DocumentFetchResult::Failed
        ));
        assert!(matches!(
            fetcher.fetch_document(
                &ResourceRequest::plain_get("data:text/html,local"),
                DocumentFetchKind::Iframe
            ),
            DocumentFetchResult::Unsupported
        ));
    }

    #[test]
    fn missing_local_resource_is_a_clean_miss() {
        assert!(LocalFetcher.fetch("/no/such/pelt/file.html").is_none());
    }

    #[test]
    fn local_get_query_does_not_become_part_of_the_filename() {
        let fixture = std::env::temp_dir().join(format!(
            "pelt-local-form-{}-{}.html",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock after epoch")
                .as_nanos()
        ));
        fs::write(&fixture, b"submitted").expect("write local form target");
        let addressed = format!("{}?note=cedar", fixture.display());
        let response = LocalFetcher
            .fetch_response(&addressed)
            .expect("query-addressed local target");
        assert_eq!(response.final_url, addressed);
        assert_eq!(response.bytes, b"submitted");
        fs::remove_file(fixture).expect("remove local form target");
    }

    #[test]
    fn remote_schemes_are_the_fallbacks_and_never_the_filesystem() {
        struct Canned;
        impl ResourceFetcher for Canned {
            fn fetch_request(
                &self,
                _request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }

            fn fetch(&self, url: &str) -> Option<Vec<u8>> {
                Some(url.as_bytes().to_vec())
            }
        }
        assert!(LocalFetcher.fetch("https://example.invalid/page").is_none());
        assert!(LocalFetcher.fetch("gemini://capsule.invalid/").is_none());
        let composed = LocalFetcher.with_fallback(Canned);
        assert_eq!(
            composed.fetch_response("https://example.invalid/page"),
            Some(ResourceResponse::new(
                "https://example.invalid/page",
                b"https://example.invalid/page".to_vec()
            ))
        );
        assert!(composed.fetch("/no/such/pelt/file.html").is_none());
        assert!(composed
            .fetch_request(&ResourceRequest::plain_get("https://example.invalid/page"))
            .is_none(), "a byte-only remote fallback cannot invent HTTP metadata");
    }

    #[test]
    fn local_plain_get_explicitly_supplies_synthetic_metadata() {
        let request = ResourceRequest::plain_get("data:text/plain,hello");
        let response = LocalFetcher.fetch_request(&request).expect("local plain GET");
        assert_eq!(response.bytes, b"hello");
        assert_eq!(response.status, 200);
        assert_eq!(response.response_type, "basic");
        assert_eq!(response.final_url, request.url);
        let mut unsupported = request;
        unsupported.method = "POST".into();
        assert!(LocalFetcher.fetch_request(&unsupported).is_none());
    }

    #[test]
    fn colon_only_schemes_do_not_receive_local_success_metadata() {
        for address in ["about:blank", "mailto:user@example.test", "custom+scheme:item"] {
            assert!(!is_local(address));
            assert!(LocalFetcher.fetch_request(&ResourceRequest::plain_get(address)).is_none());
        }
        assert!(is_local("C:\\pages\\a.html"));
        assert!(is_local("/tmp/a:b.html"));
    }
}
