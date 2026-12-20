use std::sync::Arc;

use cookie::SameSite;
use url::Url;

use crate::altsvc::{AltSvcStore, InMemoryAltSvc};
use crate::cache::{HttpCache, NoHttpCache};
use crate::cookie_jar::InMemoryCookieJar;
use crate::cors::{InMemoryPreflightCache, PreflightCache};
use crate::hsts::{HstsStore, InMemoryHsts};
use crate::transport::{Transport, default_transport};

pub struct FetchContext {
    pub cookies: Box<dyn CookieStore>,
    pub cache: Arc<dyn HttpCache>,
    pub csp: Box<dyn CspChecker>,
    pub hsts: Box<dyn HstsStore>,
    pub preflight: Box<dyn PreflightCache>,
    pub alt_svc: Box<dyn AltSvcStore>,
    pub transport: Arc<dyn Transport>,
    pub redirect_limit: u32,
    pub cache_max_body_bytes: u64,
    pub response_max_body_bytes: Option<usize>,
}

impl FetchContext {
    pub const DEFAULT_REDIRECT_LIMIT: u32 = 20;

    pub const DEFAULT_CACHE_MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;

    pub fn permissive() -> Self {
        Self {
            cookies: Box::new(InMemoryCookieJar::default()),
            cache: Arc::new(NoHttpCache),
            csp: Box::new(AllowAllCsp),
            hsts: Box::new(InMemoryHsts::new()),
            preflight: Box::new(InMemoryPreflightCache::new()),
            alt_svc: Box::new(InMemoryAltSvc::new()),
            transport: default_transport(),
            redirect_limit: Self::DEFAULT_REDIRECT_LIMIT,
            cache_max_body_bytes: Self::DEFAULT_CACHE_MAX_BODY_BYTES,
            response_max_body_bytes: None,
        }
    }

    pub fn with_redirect_limit(mut self, redirect_limit: u32) -> Self {
        self.redirect_limit = redirect_limit;
        self
    }

    pub fn with_transport(mut self, transport: Arc<dyn Transport>) -> Self {
        self.transport = transport;
        self
    }

    pub fn with_cache_max_body_bytes(mut self, cache_max_body_bytes: u64) -> Self {
        self.cache_max_body_bytes = cache_max_body_bytes;
        self
    }

    pub fn with_response_max_body_bytes(mut self, max: usize) -> Self {
        self.response_max_body_bytes = Some(max);
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SameSiteContext {
    pub same_site: bool,
    pub top_level_navigation: bool,
}

impl SameSiteContext {
    pub fn same_site() -> Self {
        Self {
            same_site: true,
            top_level_navigation: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CookieRecord {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub host_only: bool,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<SameSite>,
    pub expires: Option<f64>,
}

pub trait CookieStore: Send + Sync {
    fn cookies_for(&self, url: &Url, ctx: SameSiteContext) -> Vec<String>;
    fn records_for(&self, url: &Url, ctx: SameSiteContext) -> Vec<CookieRecord> {
        let host = url.host_str().unwrap_or_default().to_string();
        let secure = url.scheme() == "https";
        self.cookies_for(url, ctx)
            .into_iter()
            .filter_map(|pair| {
                let (name, value) = pair.split_once('=')?;
                Some(CookieRecord {
                    name: name.to_string(),
                    value: value.to_string(),
                    domain: host.clone(),
                    host_only: true,
                    path: "/".to_string(),
                    secure,
                    http_only: false,
                    same_site: None,
                    expires: None,
                })
            })
            .collect()
    }
    fn set_cookie(&self, url: &Url, set_cookie_header: &str);
}

pub trait CspChecker: Send + Sync {
    fn allows_connect(&self, url: &Url) -> bool;
}

pub struct AllowAllCsp;

impl CspChecker for AllowAllCsp {
    fn allows_connect(&self, _url: &Url) -> bool {
        true
    }
}
