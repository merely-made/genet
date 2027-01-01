#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OpenerPolicy {
    #[default]
    UnsafeNone,
    SameOriginAllowPopups,
    SameOrigin,
    SameOriginPlusCoep,
    NoopenerAllowPopups,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OpenerPolicies {
    pub enforced: OpenerPolicy,
    pub report_only: OpenerPolicy,
    pub endpoint: Option<String>,
    pub report_endpoint: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GroupSwitch {
    pub enforced: bool,
    pub report_only: bool,
}

impl OpenerPolicy {
    pub fn parse(header: Option<&str>) -> Self {
        let token = header
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        match token.to_ascii_lowercase().as_str() {
            "same-origin" => Self::SameOrigin,
            "same-origin-allow-popups" => Self::SameOriginAllowPopups,
            "noopener-allow-popups" => Self::NoopenerAllowPopups,
            _ => Self::UnsafeNone,
        }
    }

    fn split(self, next: Self, initial: bool, same_origin: bool) -> bool {
        if initial {
            if next == Self::NoopenerAllowPopups {
                return true;
            }
            if matches!(
                self,
                Self::SameOriginAllowPopups | Self::NoopenerAllowPopups
            ) && next == Self::UnsafeNone
            {
                return false;
            }
        }
        self != next || (self != Self::UnsafeNone && !same_origin)
    }
}

impl OpenerPolicies {
    pub fn from_headers(headers: &[(String, String)], trustworthy: bool) -> Self {
        if !trustworthy {
            return Self::default();
        }
        let read = |name: &str| {
            let mut values = headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str());
            let first = values.next()?;
            values.next().is_none().then_some(first)
        };
        let policy = |suffix: &str| {
            let header = read(&format!("cross-origin-opener-policy{suffix}"));
            let mut policy = OpenerPolicy::parse(header);
            if policy == OpenerPolicy::SameOrigin {
                let isolates = |name| {
                    let value = read(name)
                        .and_then(|value| value.split(';').next())
                        .map(str::trim);
                    matches!(value, Some("require-corp" | "credentialless"))
                };
                if isolates("cross-origin-embedder-policy")
                    || (!suffix.is_empty() && isolates("cross-origin-embedder-policy-report-only"))
                {
                    policy = OpenerPolicy::SameOriginPlusCoep;
                }
            }
            let endpoint = header.and_then(|value| {
                value.split(';').skip(1).find_map(|item| {
                    let name = item
                        .trim()
                        .strip_prefix("report-to=\"")?
                        .strip_suffix('"')?;
                    (!name.is_empty() && !name.contains('"')).then(|| name.to_owned())
                })
            });
            (policy, endpoint)
        };
        let (enforced, endpoint) = policy("");
        let (report_only, report_endpoint) = policy("-report-only");
        Self {
            enforced,
            report_only,
            endpoint,
            report_endpoint,
        }
    }

    pub fn group_switch(&self, next: &Self, initial: bool, same_origin: bool) -> GroupSwitch {
        let split = |old: OpenerPolicy, new| old.split(new, initial, same_origin);
        GroupSwitch {
            enforced: split(self.enforced, next.enforced),
            report_only: split(self.report_only, next.report_only)
                && (split(self.enforced, next.report_only)
                    || split(self.report_only, next.enforced)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(policy: &str, report: &str) -> OpenerPolicies {
        OpenerPolicies::from_headers(
            &[
                ("Cross-Origin-Opener-Policy".into(), policy.into()),
                (
                    "Cross-Origin-Opener-Policy-Report-Only".into(),
                    report.into(),
                ),
            ],
            true,
        )
    }

    #[test]
    fn initial_popup_exception_does_not_apply_to_later_navigation() {
        let source = headers("same-origin-allow-popups", "");
        let plain = OpenerPolicies::default();
        assert!(!source.group_switch(&plain, true, false).enforced);
        assert!(source.group_switch(&plain, false, true).enforced);
        let detached = headers("noopener-allow-popups", "");
        assert!(detached.group_switch(&detached, true, true).enforced);
        assert!(!detached.group_switch(&detached, false, true).enforced);
    }

    #[test]
    fn origin_and_report_only_are_independent() {
        let strict = headers("same-origin", "");
        assert!(!strict.group_switch(&strict, true, true).enforced);
        assert!(strict.group_switch(&strict, true, false).enforced);
        let trial = headers("", "same-origin; report-to=\"demo\"");
        assert_eq!(trial.report_endpoint.as_deref(), Some("demo"));
        let split = trial.group_switch(&OpenerPolicies::default(), false, false);
        assert!(split.report_only && !split.enforced);
    }

    #[test]
    fn report_only_considers_both_embedder_policies() {
        for suffix in ["", "-report-only"] {
            let response = OpenerPolicies::from_headers(
                &[
                    ("cross-origin-opener-policy".into(), "same-origin".into()),
                    (
                        "cross-origin-opener-policy-report-only".into(),
                        "same-origin".into(),
                    ),
                    (
                        format!("cross-origin-embedder-policy{suffix}"),
                        "credentialless".into(),
                    ),
                ],
                true,
            );
            assert_eq!(response.report_only, OpenerPolicy::SameOriginPlusCoep);
            assert_eq!(
                response.enforced == OpenerPolicy::SameOriginPlusCoep,
                suffix.is_empty()
            );
        }
    }

    #[test]
    fn embedder_policy_and_secure_context_matter() {
        let h = [
            ("cross-origin-opener-policy".into(), "same-origin".into()),
            ("Cross-Origin-Embedder-Policy".into(), "require-corp".into()),
        ];
        let secure = OpenerPolicies::from_headers(&h, true);
        assert!(
            secure
                .group_switch(&headers("same-origin", ""), false, true)
                .enforced
        );
        assert_eq!(
            OpenerPolicies::from_headers(&h, false),
            OpenerPolicies::default()
        );
    }
}
