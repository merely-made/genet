use super::*;

#[derive(Clone)]
pub struct NamedServer {
    pub url: Url,
    pub port: Option<u16>,
    pub transport_specified: bool,
}
impl From<Url> for NamedServer {
    fn from(url: Url) -> Self {
        Self {
            port: Some(url.port),
            transport_specified: url.scheme == SchemeType::Turn,
            url,
        }
    }
}
impl NamedServer {
    pub(super) fn metadata(url: &Url, port: Option<u16>, transport_specified: bool) -> String {
        if port.is_some() {
            return url.to_string();
        }
        let query = if url.scheme == SchemeType::Turn && transport_specified {
            "?transport=udp"
        } else {
            ""
        };
        format!("{}:{}{}", url.scheme, url.host, query)
    }
}
