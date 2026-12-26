use bytes::Bytes;
pub use genet_host_api::Destination;
use url::{Origin, Url};

#[derive(Clone, Debug)]
pub struct Request {
    pub url: Url,
    pub method: Method,
    pub headers: Vec<(String, String)>,
    pub body: Option<Bytes>,
    pub mode: RequestMode,
    pub credentials: Credentials,
    pub redirect: RedirectMode,
    pub origin: Option<Origin>,
    pub visited_page: Option<Url>,
    pub destination: Destination,
    pub cache: CacheMode,
    pub referrer: Option<Url>,
    pub referrer_policy: ReferrerPolicy,
    pub integrity: String,
    pub upgrade_insecure_requests: bool,
    pub block_all_mixed_content: bool,
    pub user_activation: bool,
}

impl Request {
    pub fn from_host(host: &genet_host_api::ResourceRequest) -> Option<Self> {
        let url = Url::parse(&host.url).ok()?;
        if !matches!(url.scheme(), "http" | "https" | "data") {
            return None;
        }
        let mut request = Self::get(url);
        request.method = match host.method.as_str() {
            "GET" => Method::Get,
            "HEAD" => Method::Head,
            "POST" => Method::Post,
            "PUT" => Method::Put,
            "DELETE" => Method::Delete,
            "PATCH" => Method::Patch,
            "OPTIONS" => Method::Options,
            other if valid_method_token(other) => Method::Other(other.into()),
            _ => return None,
        };
        request.headers = host.headers.clone();
        request.body = host.body.clone().map(Into::into);
        request.cache = match host.cache.as_str() {
            "default" => CacheMode::Default,
            "no-store" => CacheMode::NoStore,
            "reload" => CacheMode::Reload,
            "no-cache" => CacheMode::NoCache,
            "force-cache" => CacheMode::ForceCache,
            "only-if-cached" => CacheMode::OnlyIfCached,
            _ => return None,
        };
        request.redirect = match host.redirect.as_str() {
            "follow" => RedirectMode::Follow,
            "error" => RedirectMode::Error,
            "manual" => RedirectMode::Manual,
            _ => return None,
        };
        request.mode = match host.mode.as_str() {
            "cors" => RequestMode::Cors,
            "no-cors" => RequestMode::NoCors,
            "same-origin" => RequestMode::SameOrigin,
            "navigate" => RequestMode::Navigate,
            _ => return None,
        };
        request.referrer = if host.referrer.is_empty() {
            None
        } else {
            Some(Url::parse(&host.referrer).ok()?)
        };
        request.origin = if host.origin.is_empty() {
            request.referrer.as_ref().map(Url::origin)
        } else {
            let page = Url::parse(&host.origin);
            Some(page.map_or_else(|_| Origin::new_opaque(), |page| page.origin()))
        };
        request.referrer_policy = match host.referrer_policy.as_str() {
            "" => ReferrerPolicy::Empty,
            "no-referrer" => ReferrerPolicy::NoReferrer,
            "no-referrer-when-downgrade" => ReferrerPolicy::NoReferrerWhenDowngrade,
            "same-origin" => ReferrerPolicy::SameOrigin,
            "origin" => ReferrerPolicy::Origin,
            "strict-origin" => ReferrerPolicy::StrictOrigin,
            "origin-when-cross-origin" => ReferrerPolicy::OriginWhenCrossOrigin,
            "strict-origin-when-cross-origin" => ReferrerPolicy::StrictOriginWhenCrossOrigin,
            "unsafe-url" => ReferrerPolicy::UnsafeUrl,
            _ => return None,
        };
        request.credentials = match host.credentials.as_str() {
            "omit" => Credentials::Omit,
            "same-origin" => Credentials::SameOrigin,
            "include" => Credentials::Include,
            _ => return None,
        };
        request.visited_page = host
            .visited_page
            .as_deref()
            .and_then(|page| Url::parse(page).ok());
        request.integrity = host.integrity.clone();
        request.upgrade_insecure_requests = host.upgrade_insecure_requests;
        request.block_all_mixed_content = host.block_all_mixed_content;
        request.user_activation = host.user_activation;
        request.destination = match host.destination {
            Destination::Empty if request.mode == RequestMode::Navigate => Destination::Document,
            stated => stated,
        };
        Some(request)
    }

    pub fn get(url: Url) -> Self {
        Self {
            url,
            method: Method::Get,
            headers: Vec::new(),
            body: None,
            mode: RequestMode::default(),
            credentials: Credentials::default(),
            redirect: RedirectMode::default(),
            origin: None,
            visited_page: None,
            destination: Destination::default(),
            cache: CacheMode::default(),
            referrer: None,
            referrer_policy: ReferrerPolicy::default(),
            integrity: String::new(),
            upgrade_insecure_requests: false,
            block_all_mixed_content: false,
            user_activation: false,
        }
    }

    pub fn with_destination(mut self, destination: Destination) -> Self {
        self.destination = destination;
        self
    }

    pub fn with_visited_page(mut self, page: Url) -> Self {
        self.visited_page = Some(page);
        self
    }

    pub fn with_origin(mut self, origin: Origin) -> Self {
        self.origin = Some(origin);
        self
    }
}

fn valid_method_token(token: &str) -> bool {
    !token.is_empty()
        && token.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CacheMode {
    #[default]
    Default,
    NoStore,
    Reload,
    NoCache,
    ForceCache,
    OnlyIfCached,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Delete,
    Patch,
    Options,
    Other(String),
}

impl Method {
    pub fn as_str(&self) -> &str {
        match self {
            Method::Get => "GET",
            Method::Head => "HEAD",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
            Method::Patch => "PATCH",
            Method::Options => "OPTIONS",
            Method::Other(m) => m,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RequestMode {
    #[default]
    Cors,
    SameOrigin,
    NoCors,
    Navigate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Credentials {
    #[default]
    SameOrigin,
    Omit,
    Include,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ReferrerPolicy {
    #[default]
    Empty,
    NoReferrer,
    NoReferrerWhenDowngrade,
    SameOrigin,
    Origin,
    StrictOrigin,
    OriginWhenCrossOrigin,
    StrictOriginWhenCrossOrigin,
    UnsafeUrl,
}

impl ReferrerPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "",
            Self::NoReferrer => "no-referrer",
            Self::NoReferrerWhenDowngrade => "no-referrer-when-downgrade",
            Self::SameOrigin => "same-origin",
            Self::Origin => "origin",
            Self::StrictOrigin => "strict-origin",
            Self::OriginWhenCrossOrigin => "origin-when-cross-origin",
            Self::StrictOriginWhenCrossOrigin => "strict-origin-when-cross-origin",
            Self::UnsafeUrl => "unsafe-url",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RedirectMode {
    #[default]
    Follow,
    Error,
    Manual,
}

#[cfg(test)]
mod host_request_mapping {
    use super::*;

    #[test]
    fn host_request_keeps_all_transport_semantics() {
        let mut host = genet_host_api::ResourceRequest::plain_get("https://site.test/submit");
        host.method = "REPORT".into();
        host.headers = vec![("content-type".into(), "application/octet-stream".into())];
        host.body = Some(vec![0, 128, 255]);
        host.cache = "no-store".into();
        host.redirect = "manual".into();
        host.mode = "navigate".into();
        host.referrer = "https://site.test/start".into();
        host.referrer_policy = "strict-origin".into();
        host.credentials = "include".into();
        host.integrity = "sha256-example".into();
        host.visited_page = Some("https://visited.test/page".into());
        host.upgrade_insecure_requests = true;
        host.block_all_mixed_content = true;
        let request = Request::from_host(&host).expect("supported host request");
        assert_eq!(request.url.as_str(), host.url);
        assert_eq!(request.method, Method::Other("REPORT".into()));
        assert_eq!(request.headers, host.headers);
        assert_eq!(request.body.unwrap().as_ref(), &[0, 128, 255]);
        assert_eq!(request.cache, CacheMode::NoStore);
        assert_eq!(request.redirect, RedirectMode::Manual);
        assert_eq!(request.mode, RequestMode::Navigate);
        assert_eq!(request.referrer.unwrap().as_str(), host.referrer);
        assert_eq!(
            request.origin.unwrap(),
            Url::parse(&host.referrer).unwrap().origin()
        );
        assert_eq!(
            request.visited_page.unwrap().as_str(),
            "https://visited.test/page"
        );
        assert_eq!(request.referrer_policy, ReferrerPolicy::StrictOrigin);
        assert_eq!(request.credentials, Credentials::Include);
        assert_eq!(request.destination, Destination::Document);
        assert_eq!(request.integrity, host.integrity);
        assert!(request.upgrade_insecure_requests && request.block_all_mixed_content);
        let plain = Request::from_host(&genet_host_api::ResourceRequest::plain_get(
            "https://site.test/",
        ))
        .unwrap();
        assert!(!plain.upgrade_insecure_requests && !plain.block_all_mixed_content);
    }

    #[test]
    fn a_request_keeps_what_it_is_for() {
        let mut host = genet_host_api::ResourceRequest::plain_get("https://site.test/a");
        for (mode, stated, kept) in [
            ("cors", Destination::Empty, Destination::Empty),
            ("cors", Destination::Font, Destination::Font),
            ("navigate", Destination::Empty, Destination::Document),
            ("navigate", Destination::Iframe, Destination::Iframe),
        ] {
            host.mode = mode.into();
            host.destination = stated;
            let request = Request::from_host(&host).expect("supported host request");
            assert_eq!(request.destination, kept);
        }
    }

    #[test]
    fn a_stated_origin_wins_over_the_referrer() {
        let mut host = genet_host_api::ResourceRequest::plain_get("https://other.test/data");
        let origin = |host: &genet_host_api::ResourceRequest| {
            let request = Request::from_host(host).expect("supported host request");
            request.origin
        };
        assert_eq!(origin(&host), None);
        let page = Url::parse("https://page.test/").unwrap().origin();
        for stated in ["https://page.test", "https://page.test/deep/article?x#y"] {
            host.origin = stated.into();
            host.referrer = String::new();
            assert_eq!(origin(&host), Some(page.clone()));
            host.referrer = "https://other.test/".into();
            assert_eq!(origin(&host), Some(page.clone()));
        }
        for elsewhere in [
            "null",
            "file:///home/me/notes.html",
            "gemini://capsule.test/",
        ] {
            host.origin = elsewhere.into();
            assert!(origin(&host).is_some_and(|origin| !origin.is_tuple()));
        }
    }

    #[test]
    fn only_addresses_a_fetch_can_answer_are_taken() {
        for (url, taken) in [
            ("https://site.test/", true),
            ("http://site.test/", true),
            ("data:,hello", true),
            ("file:///home/me/notes.html", false),
            ("gemini://capsule.test/", false),
            ("notes.html", false),
        ] {
            let host = genet_host_api::ResourceRequest::plain_get(url);
            assert_eq!(Request::from_host(&host).is_some(), taken, "{url}");
        }
    }

    #[test]
    fn unknown_host_policy_is_refused() {
        let mut host = genet_host_api::ResourceRequest::plain_get("https://site.test/");
        host.cache = "stale-if-convenient".into();
        assert!(Request::from_host(&host).is_none());
        host.cache = "default".into();
        host.credentials = "ambient".into();
        assert!(Request::from_host(&host).is_none());
        host.credentials = "same-origin".into();
        host.method = "BAD METHOD".into();
        assert!(Request::from_host(&host).is_none());
    }
}
