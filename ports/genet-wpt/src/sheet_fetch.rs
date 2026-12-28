use genet_host_api::{
    Destination, ResourceFetchResponse, ResourceFetcher, ResourceRequest, ResourceResponse,
};
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, ScriptResourceLoader};

use crate::disk_fetch::DiskFetch;

const FONT_EXTENSIONS: [&str; 4] = [".ttf", ".otf", ".woff", ".woff2"];

pub(crate) struct StylesheetRoute(pub(crate) Option<Box<dyn ScriptResourceLoader>>);

impl ResourceFetcher for StylesheetRoute {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let route = self.0.as_ref()?;
        let path = url
            .split(['#', '?'])
            .next()
            .unwrap_or(url)
            .to_ascii_lowercase();
        if path.ends_with(".css") {
            return route
                .load_bytes(url)
                .or_else(|| route.load(url).map(String::into_bytes));
        }
        if FONT_EXTENSIONS
            .iter()
            .any(|extension| path.ends_with(extension))
        {
            return route.load_bytes(url);
        }
        None
    }

    fn fetch_request(&self, _request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        if !url.starts_with("data:") {
            let bytes = self.fetch(url)?;
            return Some(ResourceResponse::new(url, bytes));
        }
        let address = data_url::DataUrl::process(url).ok()?;
        let (bytes, _) = address.decode_to_vec().ok()?;
        let content_type = address.mime_type().to_string();
        Some(ResourceResponse::new(url, bytes).with_content_type(content_type))
    }

    fn fetch_for(&self, url: &str, destination: Destination) -> Option<ResourceResponse> {
        let route = self
            .0
            .as_ref()
            .filter(|_| destination == Destination::Style);
        let Some(answer) = route.and_then(|route| route.load_document(url)) else {
            return self.fetch_response(url);
        };
        let is_type = |(name, _): &&(String, String)| name.eq_ignore_ascii_case("content-type");
        let content_type = answer.headers.iter().find(is_type);
        let is_there = !answer.network_error && (200..300).contains(&answer.status);
        is_there.then(|| ResourceResponse {
            content_type: content_type.map(|(_, value)| value.clone()),
            ..ResourceResponse::new(answer.url, answer.body)
        })
    }
}

/// The sheets of a test on disk, with the headers that the files beside them name.
pub(crate) struct DiskSheets {
    pub(crate) files: DiskFetch,
    pub(crate) others: Box<dyn ScriptResourceLoader>,
}

impl ScriptResourceLoader for DiskSheets {
    fn load(&self, url: &str) -> Option<String> {
        self.others.load(url)
    }

    fn load_bytes(&self, url: &str) -> Option<Vec<u8>> {
        self.others.load_bytes(url)
    }

    fn load_document(&self, url: &str) -> Option<FetchOutcome> {
        let answer = self.files.fetch(FetchRequest {
            mode: "no-cors".to_owned(),
            destination: Destination::Style,
            ..FetchRequest::plain_get(url)
        });
        (!answer.network_error).then_some(answer)
    }
}

#[cfg(feature = "netfetch")]
pub(crate) struct ServerSheets(pub(crate) String);

#[cfg(feature = "netfetch")]
impl ScriptResourceLoader for ServerSheets {
    fn load(&self, url: &str) -> Option<String> {
        let absolute = url::Url::parse(&self.0).ok()?.join(url).ok()?;
        crate::net::http_get(absolute.as_str())
    }

    fn load_document(&self, url: &str) -> Option<FetchOutcome> {
        url.starts_with("http").then(|| {
            let page = genet_host_api::PageContext::visited(&self.0);
            let request = page.request(url, Destination::Style);
            crate::net::http_get_sheet(request).unwrap_or_else(FetchOutcome::network_error)
        })
    }
}

#[cfg(all(test, feature = "netfetch"))]
#[test]
fn server_sheets_ask_as_the_page_and_read_cross_origin_css() {
    let mut server = mockito::Server::new();
    let sheet = server
        .mock("GET", "/style")
        .match_header("sec-fetch-site", "cross-site")
        .match_header("sec-fetch-mode", "no-cors")
        .match_header("sec-fetch-dest", "style")
        .with_header("content-type", "text/css")
        .with_body("body {}")
        .expect(1)
        .create();
    let loader = ServerSheets("https://web-platform.test/page".into());
    let route = StylesheetRoute(Some(Box::new(loader)));
    let url = format!("{}/style", server.url());
    let response = route.fetch_for(&url, Destination::Style).unwrap();
    sheet.assert();
    assert_eq!(response.content_type.as_deref(), Some("text/css"));
    assert_eq!(response.bytes, b"body {}");
}
