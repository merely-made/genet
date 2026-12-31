use super::*;
use browsing_context_api::{OpenerPolicies, OpenerPolicy};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ReportDisposition {
    Enforce,
    Reporting,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum OpenerReportBody {
    From {
        next_response_url: Option<String>,
    },
    To {
        previous_response_url: Option<String>,
        referrer: String,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct OpenerReport {
    pub endpoint: String,
    pub url: String,
    pub disposition: ReportDisposition,
    pub effective_policy: OpenerPolicy,
    pub body: OpenerReportBody,
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub fn set_opener_report_handler(&mut self, handler: impl Fn(OpenerReport) + 'static) {
        self.agent.borrow_mut().frames.windows.report = Some(Rc::new(handler));
    }
}

fn sanitized(url: &str) -> Option<String> {
    let mut value = url::Url::parse(url).ok()?;
    let _ = value.set_username("");
    let _ = value.set_password(None);
    value.set_fragment(None);
    Some(value.into())
}

fn emit(
    handler: &dyn Fn(OpenerReport),
    policy: &OpenerPolicies,
    disposition: ReportDisposition,
    url: &str,
    body: OpenerReportBody,
) {
    let (endpoint, effective_policy) = match disposition {
        ReportDisposition::Enforce => (&policy.endpoint, policy.enforced),
        ReportDisposition::Reporting => (&policy.report_endpoint, policy.report_only),
    };
    if let (Some(endpoint), Some(url)) = (endpoint, sanitized(url)) {
        handler(OpenerReport {
            endpoint: endpoint.clone(),
            url,
            disposition,
            effective_policy,
            body,
        });
    }
}

fn active_policy(a: &crate::AgentState, realm: RealmId) -> OpenerPolicies {
    let Some(context) = a.frames.context_of(realm) else {
        return OpenerPolicies::default();
    };
    if let Some(initial) = a.frames.windows.inherited.get(&context) {
        return initial.clone();
    }
    let Some(host) = a.hosts.get(&realm) else {
        return OpenerPolicies::default();
    };
    let host = host.borrow();
    OpenerPolicies::from_headers(&host.document_response_headers, host.secure_context.0)
}

pub(super) fn inherited_policy(a: &crate::AgentState, from: RealmId) -> OpenerPolicies {
    let root = a.frames.root_of(from);
    if a.frames.same_origin(from, root) {
        active_policy(a, root)
    } else {
        OpenerPolicies::default()
    }
}

pub(crate) fn enforce(
    a: &crate::AgentState,
    target: RealmId,
    url: &str,
    response_headers: &[(String, String)],
    referrer: &str,
    self_navigation: bool,
) -> bool {
    let Some(tree) = a.frames.tree.as_ref() else {
        return false;
    };
    let Some(id) = a.frames.context_of(target) else {
        return false;
    };
    let Some(context) = tree.get(id) else {
        return false;
    };
    let document = context.document();
    let active = active_policy(a, target);
    let response = OpenerPolicies::from_headers(
        response_headers,
        crate::secure_context::potentially_trustworthy(url).unwrap_or(false),
    );
    let same = !context.sandbox().contains(SandboxFlags::ORIGIN)
        && document
            .origin
            .is_same_origin(&Origin::of_url(url, u64::MAX));
    let split = active.group_switch(&response, document.initial_about_blank, same);
    let Some(handler) = a.frames.windows.report.as_deref() else {
        return split.enforced;
    };
    if !tree.has_group_peer(id) {
        return split.enforced;
    }
    for (needed, disposition) in [
        (split.enforced, ReportDisposition::Enforce),
        (split.report_only, ReportDisposition::Reporting),
    ] {
        if needed {
            emit(
                handler,
                &response,
                disposition,
                url,
                OpenerReportBody::To {
                    previous_response_url: if same { sanitized(&document.url) } else { None },
                    referrer: referrer.to_owned(),
                },
            );
            emit(
                handler,
                &active,
                disposition,
                &document.url,
                OpenerReportBody::From {
                    next_response_url: if same || self_navigation {
                        sanitized(url)
                    } else {
                        None
                    },
                },
            );
        }
    }
    split.enforced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_credentials_and_fragments_from_report_urls() {
        assert_eq!(
            sanitized("https://name:pass@host.test/p?q=1#frag").as_deref(),
            Some("https://host.test/p?q=1")
        );
    }
}
