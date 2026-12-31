use std::fmt;
use std::str::FromStr;

pub mod asker;
pub mod destination;
pub mod navigation;
pub mod page;
pub mod referrer;
pub mod referrer_policy;
pub mod window;

pub use asker::Asker;
pub use destination::Destination;
pub use navigation::resolve_href;
pub use page::{PageContext, PageFetcher};
pub use window::{WindowAnswer, WindowId, WindowPlace, WindowPolicy, WindowRequest};

/// How Genet introduces itself to servers and to scripts.
pub const USER_AGENT: &str = "Mozilla/5.0 (compatible; Genet)";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EngineProfile {
    #[default]
    Livery,
    Scripted,
}

impl fmt::Display for EngineProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Livery => "livery",
            Self::Scripted => "scripted",
        };
        f.write_str(name)
    }
}

impl FromStr for EngineProfile {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "livery" | "viewer" | "static" => Ok(Self::Livery),
            "scripted" | "livery-scripted" => Ok(Self::Scripted),
            other => Err(format!(
                "unknown engine profile '{other}'; expected livery or scripted (legacy aliases: viewer, static, livery-scripted)"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ShellEngineCapabilities {
    pub javascript: bool,
    pub webdriver: bool,
    pub devtools: bool,
    pub webgpu: bool,
    pub webxr: bool,
}

pub trait ShellEngine {
    fn profile(&self) -> EngineProfile;
    fn capabilities(&self) -> ShellEngineCapabilities;
}

pub struct DeferredShellEngine {
    profile: EngineProfile,
}

impl DeferredShellEngine {
    pub fn new(profile: EngineProfile) -> Self {
        Self { profile }
    }

    pub fn unavailable_message(&self) -> String {
        format!(
            "engine profile {} is reserved for a future Genet validation path",
            self.profile
        )
    }
}

impl ShellEngine for DeferredShellEngine {
    fn profile(&self) -> EngineProfile {
        self.profile
    }

    fn capabilities(&self) -> ShellEngineCapabilities {
        ShellEngineCapabilities {
            javascript: matches!(self.profile, EngineProfile::Scripted),
            ..ShellEngineCapabilities::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EngineProfile;

    #[test]
    fn legacy_profile_spellings_canonicalize_to_owned_engines() {
        assert_eq!("viewer".parse(), Ok(EngineProfile::Livery));
        assert_eq!("static".parse(), Ok(EngineProfile::Livery));
        assert_eq!("livery-scripted".parse(), Ok(EngineProfile::Scripted));
        assert_eq!(EngineProfile::default().to_string(), "livery");
    }

    #[test]
    fn retired_profiles_are_rejected() {
        assert!("browser".parse::<EngineProfile>().is_err());
        assert!("headless".parse::<EngineProfile>().is_err());
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ResourceRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub cache: String,
    pub redirect: String,
    pub mode: String,
    pub referrer: String,
    pub referrer_policy: String,
    pub credentials: String,
    pub integrity: String,
    #[serde(default)]
    pub upgrade_insecure_requests: bool,
    #[serde(default)]
    pub block_all_mixed_content: bool,
    #[serde(default)]
    pub visited_page: Option<String>,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub destination: Destination,
    #[serde(default)]
    pub user_activation: bool,
}

impl ResourceRequest {
    pub fn plain_get(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            method: "GET".into(),
            headers: Vec::new(),
            body: None,
            cache: "default".into(),
            redirect: "follow".into(),
            mode: "cors".into(),
            referrer: String::new(),
            referrer_policy: String::new(),
            credentials: "same-origin".into(),
            integrity: String::new(),
            upgrade_insecure_requests: false,
            block_all_mixed_content: false,
            visited_page: None,
            origin: String::new(),
            destination: Destination::Empty,
            user_activation: false,
        }
    }

    pub fn is_plain_get(&self) -> bool {
        self.method == "GET"
            && self.body.is_none()
            && self.headers.is_empty()
            && self.cache == "default"
            && self.redirect == "follow"
            && self.mode == "cors"
            && self.referrer.is_empty()
            && self.referrer_policy.is_empty()
            && self.credentials == "same-origin"
            && self.integrity.is_empty()
            && !self.upgrade_insecure_requests
            && !self.block_all_mixed_content
    }

    pub fn is_url_only_get(&self) -> bool {
        self.method == "GET"
            && self.body.is_none()
            && self.headers.is_empty()
            && self.redirect == "follow"
            && self.integrity.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceResponse {
    pub final_url: String,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}
impl ResourceResponse {
    pub fn new(final_url: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            final_url: final_url.into(),
            content_type: None,
            bytes,
        }
    }
    pub fn with_content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceFetchResponse {
    pub final_url: String,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub response_type: String,
    pub redirected: bool,
    pub referrer: Option<String>,
}
impl ResourceFetchResponse {
    pub fn from_local_plain_get(response: ResourceResponse) -> Self {
        let headers = response
            .content_type
            .as_ref()
            .map(|value| vec![("content-type".into(), value.clone())])
            .unwrap_or_default();
        Self {
            final_url: response.final_url,
            content_type: response.content_type,
            bytes: response.bytes,
            status: 200,
            status_text: "OK".into(),
            headers,
            response_type: "basic".into(),
            redirected: false,
            referrer: None,
        }
    }

    pub fn into_legacy_response(self) -> ResourceResponse {
        ResourceResponse {
            final_url: self.final_url,
            content_type: self.content_type,
            bytes: self.bytes,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceFetchPolicy {
    pub max_redirects: u32,
    pub max_concurrent_fetches: usize,
    pub max_response_bytes: usize,
    pub timeout: std::time::Duration,
}

impl Default for ResourceFetchPolicy {
    fn default() -> Self {
        Self {
            max_redirects: 20,
            max_concurrent_fetches: 6,
            max_response_bytes: 8 * 1024 * 1024,
            timeout: std::time::Duration::from_secs(15),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentFetchKind {
    TopLevel,
    Iframe,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DocumentFetchResult {
    Unsupported,
    Response(ResourceFetchResponse),
    Failed,
}

pub enum ResourceFetchEvent {
    Settle(Option<ResourceFetchResponse>),
    Start(ResourceFetchResponse),
    Chunk(Vec<u8>),
    Close,
    Error,
}

pub trait ResourceFetchStream: Send + Sync {
    fn request_chunk(&self);
}

pub type ResourceFetchSink = Box<dyn Fn(ResourceFetchEvent) + Send + Sync>;

pub trait ResourceFetcher {
    fn fetch(&self, url: &str) -> Option<Vec<u8>>;

    fn max_concurrent_fetches(&self) -> usize {
        ResourceFetchPolicy::default().max_concurrent_fetches
    }

    fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse>;

    fn answers_requests(&self) -> bool {
        false
    }

    fn start_streaming_fetch(
        &self,
        _request: &ResourceRequest,
        _deliver: ResourceFetchSink,
    ) -> Option<std::sync::Arc<dyn ResourceFetchStream>> {
        None
    }

    fn fetch_document(
        &self,
        _request: &ResourceRequest,
        _kind: DocumentFetchKind,
    ) -> DocumentFetchResult {
        DocumentFetchResult::Unsupported
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        self.fetch(url)
            .map(|bytes| ResourceResponse::new(url, bytes))
    }

    fn fetch_for(&self, url: &str, _destination: Destination) -> Option<ResourceResponse> {
        self.fetch_response(url)
    }

    fn fetch_for_page(
        &self,
        url: &str,
        destination: Destination,
        _page: &PageContext,
    ) -> Option<ResourceResponse> {
        self.fetch_for(url, destination)
    }
}

#[cfg(test)]
mod request_compatibility {
    use super::*;
    use std::cell::Cell;
    struct UrlOnly(Cell<usize>);
    impl ResourceFetcher for UrlOnly {
        fn fetch(&self, _: &str) -> Option<Vec<u8>> {
            self.0.set(self.0.get() + 1);
            Some(vec![0, 128, 255])
        }

        fn fetch_request(&self, _: &ResourceRequest) -> Option<ResourceFetchResponse> {
            None
        }
    }
    fn plain() -> ResourceRequest {
        ResourceRequest::plain_get("https://host.test/resource")
    }
    #[test]
    fn url_only_default_does_not_fabricate_success_metadata() {
        let fetcher = UrlOnly(Cell::new(0));
        assert!(fetcher.fetch_request(&plain()).is_none());
        for change in 0..12 {
            let mut request = plain();
            match change {
                0 => request.method = "POST".into(),
                1 => request.body = Some(vec![]),
                2 => request
                    .headers
                    .push(("content-type".into(), "text/plain".into())),
                3 => request.cache = "no-store".into(),
                4 => request.redirect = "manual".into(),
                5 => request.mode = "navigate".into(),
                6 => request.referrer = "https://host.test/page".into(),
                7 => request.referrer_policy = "origin".into(),
                8 => request.credentials = "include".into(),
                9 => request.upgrade_insecure_requests = true,
                10 => request.block_all_mixed_content = true,
                _ => request.integrity = "sha256-example".into(),
            }
            assert!(
                fetcher.fetch_request(&request).is_none(),
                "changed field {change} cannot be discarded"
            );
        }
        assert_eq!(fetcher.0.get(), 0);
        assert_eq!(
            fetcher.fetch("https://host.test/resource"),
            Some(vec![0, 128, 255])
        );
    }
}
