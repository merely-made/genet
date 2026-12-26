use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    Destination, DocumentFetchKind, DocumentFetchResult, PageContext, ResourceFetcher,
    ResourceRequest, ResourceResponse, referrer, referrer_policy,
};

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Asker {
    pub origin: String,
    pub referrer: String,
    pub referrer_policy: String,
    pub user_activation: bool,
}

impl Asker {
    pub fn person() -> Self {
        Self {
            user_activation: true,
            ..Self::default()
        }
    }

    pub fn page_without_referrer(url: &str) -> Self {
        Self::link(&PageContext::visited(url), Some("noreferrer"), None)
    }

    pub fn of(request: &ResourceRequest) -> Self {
        Self {
            origin: request.origin.clone(),
            referrer: request.referrer.clone(),
            referrer_policy: request.referrer_policy.clone(),
            user_activation: request.user_activation,
        }
    }

    pub fn link(page: &PageContext, rel: Option<&str>, policy: Option<&str>) -> Self {
        let request = page.request("", Destination::Document);
        Self {
            referrer_policy: match referrer_policy::of_link(rel, policy) {
                "" => request.referrer_policy,
                own => own.to_owned(),
            },
            origin: request.origin,
            referrer: request.referrer,
            user_activation: true,
        }
    }

    pub fn request(&self, url: impl Into<String>, destination: Destination) -> ResourceRequest {
        ResourceRequest {
            mode: "navigate".into(),
            credentials: "include".into(),
            origin: self.origin.clone(),
            referrer: self.referrer.clone(),
            referrer_policy: self.referrer_policy.clone(),
            user_activation: self.user_activation,
            destination,
            ..ResourceRequest::plain_get(url)
        }
    }

    pub fn open(
        &self,
        fetcher: &(impl ResourceFetcher + ?Sized),
        url: &str,
    ) -> Option<(ResourceResponse, Vec<(String, String)>)> {
        let request = self.request(url, Destination::Document);
        let mut response = match fetcher.fetch_document(&request, DocumentFetchKind::TopLevel) {
            DocumentFetchResult::Unsupported => {
                return Some((fetcher.fetch_response(url)?, Vec::new()));
            },
            DocumentFetchResult::Response(response) => response,
            DocumentFetchResult::Failed => return None,
        };
        let is_page = !matches!(response.status, 204 | 205)
            && !matches!(
                response.response_type.as_str(),
                "opaque" | "opaqueredirect" | "error"
            );
        if !is_page {
            return None;
        }
        let headers = std::mem::take(&mut response.headers);
        response.content_type = response.content_type.or_else(|| {
            let is_type = |(name, _): &&(String, String)| name.eq_ignore_ascii_case("content-type");
            Some(headers.iter().find(is_type)?.1.clone())
        });
        Some((response.into_legacy_response(), headers))
    }

    pub fn document_referrer(&self, url: &str) -> String {
        let shown = Url::parse(url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .zip(Url::parse(&self.referrer).ok())
            .and_then(|(url, referrer)| referrer::shown(&referrer, &url, &self.referrer_policy));
        shown.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_asks_as_its_page_and_may_keep_quiet_about_it() {
        let page = PageContext::visited("https://site.test/article?x#y")
            .with_referrer_policy("unsafe-url");
        let elsewhere = "https://other.test/";
        for (rel, policy, shown) in [
            (None, None, "https://site.test/article?x"),
            (
                Some("nofollow"),
                Some("bogus"),
                "https://site.test/article?x",
            ),
            (None, Some("Origin"), "https://site.test/"),
            (Some("external NoReferrer"), Some("origin"), ""),
        ] {
            let asker = Asker::link(&page, rel, policy);
            let request = asker.request(elsewhere, Destination::Document);
            assert_eq!(
                asker.document_referrer(elsewhere),
                shown,
                "{rel:?} {policy:?}"
            );
            assert_eq!(request.mode, "navigate");
            assert_eq!(request.credentials, "include");
            assert_eq!(request.origin, "https://site.test/article?x#y");
            assert!(request.user_activation);
            assert_eq!(request.visited_page, None);
            assert_eq!(Asker::of(&request), asker);
        }
    }

    #[test]
    fn a_page_nobody_linked_to_has_no_referrer() {
        let nobody = Asker::default();
        assert_eq!(nobody.document_referrer("https://site.test/"), "");
        assert!(!nobody.user_activation && Asker::person().user_activation);
        let quiet = Asker::page_without_referrer("https://site.test/a");
        assert_eq!(quiet.document_referrer("https://site.test/b"), "");
        assert_eq!(quiet.origin, "https://site.test/a");
        let page = PageContext::visited("https://site.test/");
        let asker = Asker::link(&page, None, None);
        assert_eq!(asker.document_referrer("about:blank"), "");
        assert_eq!(asker.document_referrer("http://site.test/"), "");
        assert_eq!(
            asker.document_referrer("https://site.test/b"),
            "https://site.test/"
        );
    }
}
