use super::*;
use serde_json::{Value, json};

fn endpoint(headers: &[(String, String)], name: &str, base: &str) -> Option<String> {
    let base = url::Url::parse(base).ok()?;
    if base.scheme() != "https" {
        return None;
    }
    let mut found = None;
    for (_, field) in headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("reporting-endpoints"))
    {
        let mut rest = field.trim_matches([' ', '\t']);
        loop {
            let (key, tail) = rest.split_once('=')?;
            if !key.starts_with(|c: char| c.is_ascii_lowercase() || c == '*')
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.*-".contains(&b))
            {
                return None;
            }
            let mut value = String::new();
            let mut chars = tail.strip_prefix('"')?.chars();
            loop {
                match chars.next()? {
                    '"' => break,
                    '\\' => match chars.next()? {
                        c @ ('"' | '\\') => value.push(c),
                        _ => return None,
                    },
                    c @ ' '..='~' => value.push(c),
                    _ => return None,
                }
            }
            if key == name {
                found = Some(value)
            }
            rest = chars.as_str().trim_start_matches([' ', '\t']);
            if rest.is_empty() {
                break;
            }
            rest = rest.strip_prefix(',')?.trim_start_matches([' ', '\t']);
        }
    }
    let mut url = base.join(&found?).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

fn policy_name(value: OpenerPolicy) -> &'static str {
    match value {
        OpenerPolicy::UnsafeNone => "unsafe-none",
        OpenerPolicy::SameOrigin => "same-origin",
        OpenerPolicy::SameOriginAllowPopups => "same-origin-allow-popups",
        OpenerPolicy::SameOriginPlusCoep => "same-origin-plus-COEP",
        OpenerPolicy::NoopenerAllowPopups => "noopener-allow-popups",
    }
}

fn body(report: &OpenerReport) -> Value {
    let mut value = match &report.body {
        OpenerReportBody::From { next_response_url } => {
            json!({"type":"navigation-from-response","nextResponseURL":next_response_url})
        },
        OpenerReportBody::To {
            previous_response_url,
            referrer,
        } => {
            json!({"type":"navigation-to-response","previousResponseURL":previous_response_url,"referrer":referrer})
        },
        OpenerReportBody::Access(access) => access.json(),
    };
    value["effectivePolicy"] = policy_name(report.effective_policy).into();
    value["disposition"] = match report.disposition {
        ReportDisposition::Reporting => "reporting",
        ReportDisposition::Enforce => "enforce",
    }
    .into();
    value
}

pub(super) fn deliver(
    a: &crate::AgentState,
    realm: RealmId,
    headers: &[(String, String)],
    report: OpenerReport,
) {
    if let Some(handler) = &a.frames.windows.report {
        handler(report.clone())
    }
    let Some(url) = endpoint(headers, &report.endpoint, &report.url) else {
        return;
    };
    let Some(handler) = a
        .hosts
        .get(&realm)
        .and_then(|host| host.borrow().fetch.clone())
    else {
        return;
    };
    let Ok(source) = url::Url::parse(&report.url) else {
        return;
    };
    let payload = json!([{"age":0,"type":"coop","url":report.url,"user_agent":genet_host_api::USER_AGENT,"body":body(&report)}]);
    let request = crate::FetchRequest {
        method: "POST".into(),
        origin: source.origin().ascii_serialization(),
        visited_page: Some(report.url),
        destination: Destination::Report,
        headers: vec![("Content-Type".into(), "application/reports+json".into())],
        body: Some(payload.to_string().into_bytes()),
        referrer_policy: "no-referrer".into(),
        redirect: "error".into(),
        ..crate::FetchRequest::plain_get(url)
    };
    handler.send_report(request);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_registered_secure_endpoints() {
        let find = |s: &str| {
            endpoint(
                &[("Reporting-Endpoints".into(), s.into())],
                "a",
                "https://origin.test/from",
            )
        };
        assert_eq!(
            find(r#"b="ignore", a="/log?x,y#secret""#).as_deref(),
            Some("https://origin.test/log?x,y")
        );
        for value in [
            r#"a="http://other.test/""#,
            r#"a="https://user:pass@other.test""#,
            r#"b="a""#,
            r#"a="/yes",broken"#,
            r#"a="/yes"extra"#,
        ] {
            assert!(find(value).is_none(), "{value}")
        }
    }
}
