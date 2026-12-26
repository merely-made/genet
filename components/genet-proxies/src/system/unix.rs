use super::SystemSettings;
use crate::{Exceptions, FixedProxies, read_proxy};

pub(super) fn settings() -> SystemSettings {
    let variable = |name: &str| std::env::var(name).ok();
    from_environment(&variable).map_or(SystemSettings::Desktop, SystemSettings::Fixed)
}

pub(super) fn from_environment(variable: &dyn Fn(&str) -> Option<String>) -> Option<FixedProxies> {
    let either = |name: &str| {
        let small = variable(name).filter(|text| !text.trim().is_empty());
        small.or_else(|| variable(&name.to_ascii_uppercase()))
    };
    let proxy = |name: &str| either(name).and_then(|text| read_proxy(&text));
    let proxies = FixedProxies {
        plain: proxy("http_proxy"),
        secure: proxy("https_proxy"),
        other: proxy("all_proxy"),
        exceptions: Exceptions::read(&either("no_proxy").unwrap_or_default()),
    };
    (!proxies.is_empty()).then_some(proxies)
}
