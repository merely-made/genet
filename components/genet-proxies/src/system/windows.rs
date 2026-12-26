use url::Url;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use super::{SystemSettings, server_list};
use crate::FixedProxies;

const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const POLICY: &str = r"Software\Policies\Microsoft\Windows\CurrentVersion\Internet Settings";

pub(super) fn settings() -> SystemSettings {
    let is_per_machine = LOCAL_MACHINE
        .open(POLICY)
        .and_then(|policy| policy.get_u32("ProxySettingsPerUser"))
        .is_ok_and(|per_user| per_user == 0);
    let owner = if is_per_machine {
        LOCAL_MACHINE
    } else {
        CURRENT_USER
    };
    owner
        .open(SETTINGS)
        .map_or(SystemSettings::Fixed(FixedProxies::default()), |key| {
            read(&key)
        })
}

fn read(key: &Key) -> SystemSettings {
    let text = |name| key.get_string(name).unwrap_or_default();
    let is_on = key.get_u32("ProxyEnable").is_ok_and(|on| on != 0);
    let fixed = match is_on {
        true => server_list::read(&text("ProxyServer"), &text("ProxyOverride")),
        false => FixedProxies::default(),
    };
    match Url::parse(text("AutoConfigURL").trim()) {
        Ok(script) => SystemSettings::Script(script, fixed),
        Err(_) => SystemSettings::Fixed(fixed),
    }
}
