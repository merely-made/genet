use genet_host_api::{ResourceFetchResponse, ResourceFetcher, ResourceRequest};
use script_runtime_api::ScriptResourceLoader;

const FONT_EXTENSIONS: [&str; 4] = [".ttf", ".otf", ".woff", ".woff2"];

pub(crate) struct StylesheetRoute(pub(crate) Option<Box<dyn ScriptResourceLoader>>);

impl ResourceFetcher for StylesheetRoute {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        if url.starts_with("data:") {
            let address = data_url::DataUrl::process(url).ok()?;
            return address.decode_to_vec().ok().map(|(bytes, _)| bytes);
        }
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
}

#[cfg(feature = "netfetch")]
pub(crate) struct ServerSheets(pub(crate) String);

#[cfg(feature = "netfetch")]
impl ScriptResourceLoader for ServerSheets {
    fn load(&self, url: &str) -> Option<String> {
        let absolute = url::Url::parse(&self.0).ok()?.join(url).ok()?;
        crate::net::http_get(absolute.as_str())
    }
}
