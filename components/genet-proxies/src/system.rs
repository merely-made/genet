#[cfg(all(unix, not(target_os = "macos")))]
mod desktop;
#[cfg_attr(windows, path = "system/windows.rs")]
#[cfg_attr(target_os = "macos", path = "system/macos.rs")]
#[cfg_attr(all(unix, not(target_os = "macos")), path = "system/unix.rs")]
#[cfg_attr(not(any(windows, unix)), path = "system/none.rs")]
mod platform;
#[cfg(any(windows, test))]
mod server_list;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use genet_wire::WireError;
use genet_wire::network::{Finding, Hop, NameFinder, ProxyFinder};
use url::Url;

use crate::FixedProxies;

const READ_AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemSettings {
    Fixed(FixedProxies),
    Script(Url, FixedProxies),
    Desktop,
}

impl SystemSettings {
    #[must_use]
    pub fn now() -> Self {
        platform::settings()
    }
}

pub struct SystemProxies {
    settings: Box<dyn Fn() -> SystemSettings + Send + Sync>,
    names: Option<Arc<dyn NameFinder>>,
    held: Mutex<Option<Held>>,
}

struct Held {
    read: Instant,
    settings: SystemSettings,
    finder: Arc<dyn ProxyFinder>,
}

impl SystemProxies {
    #[must_use]
    pub fn new(names: Option<Arc<dyn NameFinder>>) -> Self {
        Self::reading(names, SystemSettings::now)
    }

    fn reading(
        names: Option<Arc<dyn NameFinder>>,
        settings: impl Fn() -> SystemSettings + Send + Sync + 'static,
    ) -> Self {
        Self {
            settings: Box::new(settings),
            names,
            held: Mutex::default(),
        }
    }

    fn finder(&self) -> Arc<dyn ProxyFinder> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = held.as_ref()
            && held.read.elapsed() < READ_AGAIN
        {
            return held.finder.clone();
        }
        let settings = (self.settings)();
        let finder = match held.as_ref() {
            Some(held) if held.settings == settings => held.finder.clone(),
            _ => self.following(&settings),
        };
        *held = Some(Held {
            read: Instant::now(),
            settings,
            finder: finder.clone(),
        });
        finder
    }

    fn following(&self, settings: &SystemSettings) -> Arc<dyn ProxyFinder> {
        match settings {
            SystemSettings::Fixed(proxies) => Arc::new(proxies.clone()),
            SystemSettings::Script(address, otherwise) => {
                script(address, self.names.clone(), Arc::new(otherwise.clone()))
            },
            #[cfg(all(unix, not(target_os = "macos")))]
            SystemSettings::Desktop => Arc::new(desktop::DesktopProxies::default()),
            #[cfg(not(all(unix, not(target_os = "macos"))))]
            SystemSettings::Desktop => Arc::new(FixedProxies::default()),
        }
    }
}

impl ProxyFinder for SystemProxies {
    fn hops<'a>(&'a self, url: &'a Url) -> Finding<'a, Result<Vec<Hop>, WireError>> {
        Box::pin(async move { self.finder().hops(url).await })
    }
}

#[cfg(feature = "script")]
fn script(
    address: &Url,
    names: Option<Arc<dyn NameFinder>>,
    otherwise: Arc<dyn ProxyFinder>,
) -> Arc<dyn ProxyFinder> {
    match crate::ScriptProxies::new(address.clone(), names, Some(otherwise.clone())) {
        Ok(script) => Arc::new(script),
        Err(_) => otherwise,
    }
}

#[cfg(not(feature = "script"))]
fn script(
    _address: &Url,
    _names: Option<Arc<dyn NameFinder>>,
    otherwise: Arc<dyn ProxyFinder>,
) -> Arc<dyn ProxyFinder> {
    otherwise
}
