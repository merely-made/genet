use genet_host_api::Destination;
use url::{Origin, Url};

pub struct Asked<'a> {
    pub url: &'a Url,
    pub method: &'a str,
    pub destination: Destination,
    pub origin: Option<&'a Origin>,
    pub visited_page: Option<&'a Url>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Block,
    Rewrite(Url),
}

pub trait RequestFilter: Send + Sync {
    fn judge(&self, asked: &Asked<'_>) -> Verdict;
}

pub struct NoFilter;

impl RequestFilter for NoFilter {
    fn judge(&self, _asked: &Asked<'_>) -> Verdict {
        Verdict::Pass
    }
}
