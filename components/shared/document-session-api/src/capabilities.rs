use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityStatus {
    Supported,
    Unsupported { reason: String },
    Partial { detail: String },
}

impl CapabilityStatus {
    pub fn unsupported(reason: impl Into<String>) -> Self {
        Self::Unsupported {
            reason: reason.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentCapabilities {
    pub find_in_page: CapabilityStatus,
    pub page_zoom: CapabilityStatus,
    pub page_capture: CapabilityStatus,
    pub navigation: CapabilityStatus,
}

impl Default for DocumentCapabilities {
    fn default() -> Self {
        Self {
            find_in_page: CapabilityStatus::unsupported("find in page is not wired"),
            page_zoom: CapabilityStatus::unsupported("page zoom is not wired"),
            page_capture: CapabilityStatus::unsupported("page capture is not wired"),
            navigation: CapabilityStatus::unsupported("document navigation controls are not wired"),
        }
    }
}

pub type DocumentCapabilityStatus = CapabilityStatus;

pub type WebFeatureStatus = CapabilityStatus;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_explicitly_unavailable() {
        let caps = DocumentCapabilities::default();
        assert!(matches!(
            caps.find_in_page,
            CapabilityStatus::Unsupported { .. }
        ));
        assert!(matches!(
            caps.page_zoom,
            CapabilityStatus::Unsupported { .. }
        ));
        assert!(matches!(
            caps.page_capture,
            CapabilityStatus::Unsupported { .. }
        ));
        assert!(matches!(
            caps.navigation,
            CapabilityStatus::Unsupported { .. }
        ));
    }

    #[test]
    fn legacy_web_status_spelling_is_the_shared_type() {
        let status: WebFeatureStatus = CapabilityStatus::Supported;
        assert_eq!(status, CapabilityStatus::Supported);
    }
}
