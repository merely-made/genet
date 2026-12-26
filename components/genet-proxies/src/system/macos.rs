use genet_wire::network::{Proxy, ProxyKind};
use system_configuration::core_foundation::array::CFArray;
use system_configuration::core_foundation::base::{CFType, TCFType};
use system_configuration::core_foundation::dictionary::CFDictionary;
use system_configuration::core_foundation::number::CFNumber;
use system_configuration::core_foundation::string::CFString;
use system_configuration::dynamic_store::SCDynamicStoreBuilder;
use url::Url;

use super::SystemSettings;
use crate::{Exceptions, FixedProxies};

struct Held(CFDictionary<CFString, CFType>);

pub(super) fn settings() -> SystemSettings {
    let store = SCDynamicStoreBuilder::new("genet-proxies").build();
    let Some(held) = store.and_then(|store| store.get_proxies()).map(Held) else {
        return SystemSettings::Fixed(FixedProxies::default());
    };
    let mut exceptions = held.words("ExceptionsList");
    if held.is_on("ExcludeSimpleHostnames") {
        exceptions.push("<local>".to_owned());
    }
    let fixed = FixedProxies {
        plain: held.proxy("HTTP", ProxyKind::Http),
        secure: held.proxy("HTTPS", ProxyKind::Http),
        other: held.proxy("SOCKS", ProxyKind::Socks5),
        exceptions: Exceptions::read_exact(&exceptions.join(";")),
    };
    let script = held
        .is_on("ProxyAutoConfigEnable")
        .then(|| held.text("ProxyAutoConfigURLString"))
        .flatten();
    match script.and_then(|address| Url::parse(&address).ok()) {
        Some(address) => SystemSettings::Script(address, fixed),
        None => SystemSettings::Fixed(fixed),
    }
}

impl Held {
    fn value(&self, name: &str) -> Option<CFType> {
        self.0.find(CFString::new(name)).map(|value| value.clone())
    }

    fn number(&self, name: &str) -> Option<i32> {
        self.value(name)?.downcast::<CFNumber>()?.to_i32()
    }

    fn text(&self, name: &str) -> Option<String> {
        Some(self.value(name)?.downcast::<CFString>()?.to_string())
    }

    fn is_on(&self, name: &str) -> bool {
        self.number(name).is_some_and(|on| on != 0)
    }

    fn proxy(&self, name: &str, kind: ProxyKind) -> Option<Proxy> {
        if !self.is_on(&format!("{name}Enable")) {
            return None;
        }
        let host = self.text(&format!("{name}Proxy"))?;
        let port = self.number(&format!("{name}Port"));
        Some(Proxy {
            kind,
            host: host.trim_matches(['[', ']']).to_owned(),
            port: port.map_or(Some(crate::address::default_port(kind)), |port| {
                u16::try_from(port).ok()
            })?,
            login: None,
        })
    }

    #[allow(unsafe_code)]
    fn words(&self, name: &str) -> Vec<String> {
        let list = self
            .value(name)
            .and_then(|value| value.downcast::<CFArray>());
        let Some(list) = list else {
            return Vec::new();
        };
        list.iter()
            .map(|item| unsafe { CFType::wrap_under_get_rule(*item) })
            .filter_map(|item| item.downcast::<CFString>())
            .map(|word| word.to_string())
            .collect()
    }
}
