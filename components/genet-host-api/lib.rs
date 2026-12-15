/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Raw engine host contracts for Genet.
//!
//! Hosts keep browser chrome, platform integration, protocol UI, and automation
//! routing distinct from whichever Genet engine profile they embed. What lives
//! here is what an engine host must supply or may read: the engine profile
//! and its capabilities, the resource-fetch seam, and href resolution. The
//! application half, settings projection and surface admission, is
//! Cambium’s `surface-api`, split out under the platform boundary plan (P1) so
//! this crate depends on nothing in the workspace and Genet never names an
//! application type.

use std::fmt;
use std::str::FromStr;

pub mod navigation;

pub use navigation::resolve_href;

/// Coarse engine selection for diagnostic hosts such as standalone Pelt.
///
/// Product hosts route individual content through Inker engine ids. This enum
/// deliberately names only the two HTML capabilities that still need a CLI
/// override; windowing mode, protocol, and historical implementation names are
/// separate concerns.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EngineProfile {
    /// Script-free HTML through the owned Livery/Buckram engine. Its Inker
    /// identity is `genet.livery`.
    #[default]
    Livery,
    /// Live HTML whose scripts mutate the DOM while Livery/Buckram retain style,
    /// layout, and paint state.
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
            // Keep the shipped command spellings as input aliases while making
            // their canonical identity truthful in logs and host state.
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

/// A host-owned request, independent of the runtime and transport implementation.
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
    /// The requesting document's `upgrade-insecure-requests` policy: an `http` URL
    /// (the request's or any redirect hop's) is fetched as `https`. A host that does
    /// not honour it keeps the request as sent.
    #[serde(default)]
    pub upgrade_insecure_requests: bool,
    /// The requesting document's `block-all-mixed-content` policy: from a secure
    /// context, every `http` URL (the request's or any hop's) is a network error,
    /// with none of the usual upgrade of images and media.
    #[serde(default)]
    pub block_all_mixed_content: bool,
}

impl ResourceRequest {
    /// The common URL-only request, with every policy choice stated.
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
        }
    }

    /// Requests a URL-only host can honor without silently losing semantics.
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

    /// A GET a local file source can answer by URL alone: no body, headers or
    /// integrity. Mode, credentials and referrer carry nothing for a local
    /// file, so a user-agent request (an image's no-cors fetch) qualifies.
    pub fn is_url_only_get(&self) -> bool {
        self.method == "GET"
            && self.body.is_none()
            && self.headers.is_empty()
            && self.redirect == "follow"
            && self.integrity.is_empty()
    }
}

/// One host-owned resource response. Engines receive the final identity and a
/// bounded metadata surface, never a transport handle or mutable cache entry.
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

/// The request-aware host response. The byte-only `ResourceResponse` remains
/// for existing embedders, but metadata is never inferred from it implicitly.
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
}
impl ResourceFetchResponse {
    /// Give a local plain GET an explicit synthetic success response. Local
    /// files and data URLs have no HTTP status or response headers to preserve.
    /// Never use this for a remote response or a request with other semantics.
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
        }
    }

    /// Adapt a rich reply to a legacy byte-only document consumer. Callers
    /// must choose this lossy boundary explicitly.
    pub fn into_legacy_response(self) -> ResourceResponse {
        ResourceResponse {
            final_url: self.final_url,
            content_type: self.content_type,
            bytes: self.bytes,
        }
    }
}

/// The host-owned policy shared by one remote document-resource client: the
/// caps a host puts on redirects, concurrency, body size and time. A host
/// contract even though its enforcement is transport work, so it lives here
/// beside the fetch seam rather than with any one transport.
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

/// Whether acquired bytes become the top document or a nested iframe.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentFetchKind {
    TopLevel,
    Iframe,
}

/// A declined capability is distinct from a terminal acquisition failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DocumentFetchResult {
    Unsupported,
    Response(ResourceFetchResponse),
    Failed,
}

/// Events from an accepted asynchronous resource fetch, in delivery order.
pub enum ResourceFetchEvent {
    /// Finish without a streaming body, or fail before response headers.
    Settle(Option<ResourceFetchResponse>),
    /// Deliver the response headers. The response's bytes must be empty.
    Start(ResourceFetchResponse),
    /// Deliver one nonempty body chunk for one pull.
    Chunk(Vec<u8>),
    Close,
    /// Fail the body after delivering response headers.
    Error,
}

/// Control for an accepted stream. Dropping the last handle cancels the fetch.
pub trait ResourceFetchStream: Send + Sync {
    /// Request one chunk without blocking the script thread.
    fn request_chunk(&self);
}

pub type ResourceFetchSink = Box<dyn Fn(ResourceFetchEvent) + Send + Sync>;

/// Host-shell resource-fetch contract: turn a URL into bytes for whichever engine
/// is hosted underneath. Networking is a *platform-integration* concern the shell
/// owns — kept off the engine, which only consumes host-owned response records.
/// Impls live in the ports (a local-file fetcher, a netfetcher-backed fetcher, …);
/// an engine's own byte seams (e.g. genet's `ImageLoader`) delegate to whichever
/// the shell supplies.
pub trait ResourceFetcher {
    /// Fetch `url` to bytes, or `None` on failure / unsupported scheme.
    fn fetch(&self, url: &str) -> Option<Vec<u8>>;

    /// Maximum concurrent scripted requests this host admits before starting
    /// workers. A host with another policy overrides this along with its fetch.
    fn max_concurrent_fetches(&self) -> usize {
        ResourceFetchPolicy::default().max_concurrent_fetches
    }

    /// Answer a full host request without silently dropping its method, body,
    /// policy or response metadata. A byte-only implementation must explicitly
    /// return `None`; local plain GETs can use `from_local_plain_get`.
    fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse>;

    /// Optionally start a headers-first fetch. Returning `None` declines this
    /// request and leaves the buffered route in charge, without calling `deliver`.
    /// An accepted request delivers events in order and emits a terminal event
    /// unless cancelled. Each body chunk requires a pull from the consumer.
    fn start_streaming_fetch(
        &self,
        _request: &ResourceRequest,
        _deliver: ResourceFetchSink,
    ) -> Option<std::sync::Arc<dyn ResourceFetchStream>> {
        None
    }

    /// Acquire a document with its full request policy and response metadata.
    /// Unsupported leaves the legacy loader authoritative. Failed claims the
    /// acquisition and must never fall back to a URL-only request.
    fn fetch_document(
        &self,
        _request: &ResourceRequest,
        _kind: DocumentFetchKind,
    ) -> DocumentFetchResult {
        DocumentFetchResult::Unsupported
    }

    /// Fetch `url` with its redirect-final identity and response type. Existing
    /// byte-only hosts remain valid: their requested URL is the final identity and
    /// their content type is unknown until they opt into this richer response.
    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        self.fetch(url)
            .map(|bytes| ResourceResponse::new(url, bytes))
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
