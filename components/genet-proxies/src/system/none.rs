use super::SystemSettings;
use crate::FixedProxies;

pub(super) fn settings() -> SystemSettings {
    SystemSettings::Fixed(FixedProxies::default())
}
