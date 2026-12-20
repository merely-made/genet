use crate::browsing_context::{Origin, SandboxFlags};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OpenerPolicy {
    #[default]
    UnsafeNone,
    SameOriginAllowPopups,
    SameOrigin,
}

impl OpenerPolicy {
    pub fn parse(header: Option<&str>) -> Self {
        let Some(header) = header else {
            return OpenerPolicy::UnsafeNone;
        };
        let token = header
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match token.as_str() {
            "same-origin" => OpenerPolicy::SameOrigin,
            "same-origin-allow-popups" => OpenerPolicy::SameOriginAllowPopups,
            _ => OpenerPolicy::UnsafeNone,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EmbedderPolicy {
    #[default]
    UnsafeNone,
    Credentialless,
    RequireCorp,
}

impl EmbedderPolicy {
    pub fn parse(header: Option<&str>) -> Self {
        let Some(header) = header else {
            return EmbedderPolicy::UnsafeNone;
        };
        let token = header
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match token.as_str() {
            "require-corp" => EmbedderPolicy::RequireCorp,
            "credentialless" => EmbedderPolicy::Credentialless,
            _ => EmbedderPolicy::UnsafeNone,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CrossOriginIsolation {
    pub opener: OpenerPolicy,
    pub embedder: EmbedderPolicy,
}

impl CrossOriginIsolation {
    pub fn from_headers(opener: Option<&str>, embedder: Option<&str>) -> Self {
        Self {
            opener: OpenerPolicy::parse(opener),
            embedder: EmbedderPolicy::parse(embedder),
        }
    }

    pub fn requests_isolation(self) -> bool {
        self.opener == OpenerPolicy::SameOrigin
            && matches!(
                self.embedder,
                EmbedderPolicy::RequireCorp | EmbedderPolicy::Credentialless
            )
    }

    pub fn residual(self) -> Option<&'static str> {
        if self.requests_isolation() {
            return Some(
                "cross-origin isolation requested: agent-cluster separation, \
                 SharedArrayBuffer gating and crossOriginIsolated need a second \
                 process, which genet does not have",
            );
        }
        if self.opener != OpenerPolicy::UnsafeNone {
            return Some(
                "Cross-Origin-Opener-Policy recorded but not enforced: opener \
                 severance is a browsing-context-group split across processes",
            );
        }
        if self.embedder != EmbedderPolicy::UnsafeNone {
            return Some(
                "Cross-Origin-Embedder-Policy recorded but not enforced: \
                 subresource CORP checking is a fetch-side gate this lane did \
                 not land",
            );
        }
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentAccess {
    Full,
    CrossOriginOnly,
}

impl DocumentAccess {
    pub fn between(accessor: &Origin, target: &Origin) -> Self {
        if accessor.is_same_origin(target) {
            DocumentAccess::Full
        } else {
            DocumentAccess::CrossOriginOnly
        }
    }

    pub fn is_full(self) -> bool {
        self == DocumentAccess::Full
    }
}

pub const CROSS_ORIGIN_WINDOW_PROPERTIES: &[&str] = &[
    "blur",
    "close",
    "closed",
    "focus",
    "frames",
    "length",
    "location",
    "opener",
    "parent",
    "postMessage",
    "self",
    "top",
    "window",
];

pub const CROSS_ORIGIN_LOCATION_PROPERTIES: &[&str] = &["href", "replace"];

pub fn is_cross_origin_window_property(name: &str) -> bool {
    CROSS_ORIGIN_WINDOW_PROPERTIES.contains(&name)
        || matches!(
            name,
            "Symbol(Symbol.toStringTag)"
                | "Symbol(Symbol.hasInstance)"
                | "Symbol(Symbol.isConcatSpreadable)"
        )
        || name.strip_prefix("__index__").is_some_and(|index| {
            index.chars().all(|c| c.is_ascii_digit()) && !index.is_empty()
        })
}

pub fn target_origin_matches(target_origin: &str, sender: &Origin, target: &Origin) -> bool {
    match target_origin {
        "*" => true,
        "/" => sender.is_same_origin(target),
        explicit => Origin::of_url(explicit, u64::MAX).serialize() == target.serialize(),
    }
}

pub fn scripts_allowed(sandbox: SandboxFlags) -> bool {
    !sandbox.contains(SandboxFlags::SCRIPTS)
}

pub fn forms_allowed(sandbox: SandboxFlags) -> bool {
    !sandbox.contains(SandboxFlags::FORMS)
}

pub fn navigation_allowed(sandbox: SandboxFlags) -> bool {
    !sandbox.contains(SandboxFlags::NAVIGATION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_isolation_headers_parse_their_token_and_ignore_parameters() {
        assert_eq!(
            OpenerPolicy::parse(Some("same-origin; report-to=\"a\"")),
            OpenerPolicy::SameOrigin
        );
        assert_eq!(
            OpenerPolicy::parse(Some("  Same-Origin-Allow-Popups ")),
            OpenerPolicy::SameOriginAllowPopups
        );
        assert_eq!(
            OpenerPolicy::parse(Some("nonsense")),
            OpenerPolicy::UnsafeNone
        );
        assert_eq!(OpenerPolicy::parse(None), OpenerPolicy::UnsafeNone);
        assert_eq!(
            EmbedderPolicy::parse(Some("require-corp")),
            EmbedderPolicy::RequireCorp
        );
        assert_eq!(
            EmbedderPolicy::parse(Some("credentialless")),
            EmbedderPolicy::Credentialless
        );
        assert_eq!(EmbedderPolicy::parse(None), EmbedderPolicy::UnsafeNone);
    }

    #[test]
    fn requested_isolation_is_recorded_with_a_named_residual_rather_than_claimed() {
        let isolated =
            CrossOriginIsolation::from_headers(Some("same-origin"), Some("require-corp"));
        assert!(isolated.requests_isolation());
        assert!(isolated.residual().is_some_and(|r| r.contains("second")));
        let none = CrossOriginIsolation::default();
        assert!(!none.requests_isolation());
        assert!(none.residual().is_none());
        let coop_only = CrossOriginIsolation::from_headers(Some("same-origin"), None);
        assert!(!coop_only.requests_isolation());
        assert!(coop_only.residual().is_some());
    }

    #[test]
    fn document_access_is_full_only_between_same_origins() {
        let a = Origin::of_url("https://example.com/x", 0);
        let b = Origin::of_url("https://example.com:443/y", 0);
        let c = Origin::of_url("https://other.example/", 0);
        assert!(DocumentAccess::between(&a, &b).is_full());
        assert!(!DocumentAccess::between(&a, &c).is_full());
        assert!(!DocumentAccess::between(&Origin::Opaque(1), &Origin::Opaque(2)).is_full());
        assert!(DocumentAccess::between(&Origin::Opaque(1), &Origin::Opaque(1)).is_full());
    }

    #[test]
    fn the_cross_origin_member_list_admits_only_what_html_names() {
        for allowed in [
            "postMessage",
            "location",
            "top",
            "parent",
            "frames",
            "closed",
        ] {
            assert!(is_cross_origin_window_property(allowed), "{allowed}");
        }
        for denied in [
            "document",
            "alert",
            "name",
            "innerWidth",
            "getComputedStyle",
        ] {
            assert!(!is_cross_origin_window_property(denied), "{denied}");
        }
        assert!(is_cross_origin_window_property("__index__0"));
        assert!(!is_cross_origin_window_property("__index__"));
        assert!(is_cross_origin_window_property(
            "Symbol(Symbol.toStringTag)"
        ));
    }

    #[test]
    fn target_origin_star_slash_and_explicit_each_match_what_they_should() {
        let sender = Origin::of_url("https://a.example/", 0);
        let same = Origin::of_url("https://a.example/other", 0);
        let other = Origin::of_url("https://b.example/", 0);
        assert!(target_origin_matches("*", &sender, &other));
        assert!(target_origin_matches("/", &sender, &same));
        assert!(!target_origin_matches("/", &sender, &other));
        assert!(target_origin_matches("https://b.example", &sender, &other));
        assert!(target_origin_matches(
            "https://b.example/ignored",
            &sender,
            &other
        ));
        assert!(!target_origin_matches("https://c.example", &sender, &other));
        let opaque = Origin::Opaque(3);
        assert!(target_origin_matches("*", &sender, &opaque));
        assert!(!target_origin_matches(
            "https://a.example",
            &sender,
            &opaque
        ));
    }

    #[test]
    fn the_sandbox_gates_read_the_flag_they_name() {
        let full = SandboxFlags::parse(Some(""));
        assert!(!scripts_allowed(full));
        assert!(!forms_allowed(full));
        assert!(!navigation_allowed(full));
        let permissive = SandboxFlags::parse(Some("allow-scripts allow-forms allow-navigation"));
        assert!(scripts_allowed(permissive));
        assert!(forms_allowed(permissive));
        assert!(navigation_allowed(permissive));
        assert!(scripts_allowed(SandboxFlags::NONE));
    }
}
