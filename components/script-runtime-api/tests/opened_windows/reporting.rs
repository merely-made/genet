use super::*;
use script_runtime_api::{DocumentAnswer, FetchHandler, FetchOutcome, FetchRequest};

#[derive(Clone, Default)]
struct Reporter(Rc<RefCell<Vec<FetchRequest>>>);
impl FetchHandler for Reporter {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        self.0.borrow_mut().push(req);
        FetchOutcome::network_error()
    }
    fn fetch_document(&self, req: FetchRequest) -> Option<DocumentAnswer> {
        let mut headers = Vec::new();
        if req.url.ends_with("/enforce") || req.url.ends_with("/csp") {
            headers.push(("Cross-Origin-Opener-Policy".into(), "same-origin".into()));
        }
        if req.url.ends_with("/csp") {
            headers.push((
                "Content-Security-Policy".into(),
                "default-src 'self'; sandbox allow-scripts allow-same-origin".into(),
            ));
        }
        if req.url.contains("trial") {
            headers.push((
                "Cross-Origin-Opener-Policy-Report-Only".into(),
                "same-origin; report-to=\"audit\"".into(),
            ));
            headers.push((
                "Reporting-Endpoints".into(),
                r#"extra="/ignore", audit="/receiver?one,two#fragment""#.into(),
            ));
        }
        let source = if req.url.contains("reply") {
            "<!doctype html><script>opener.blur()</script>"
        } else {
            "<!doctype html><title>child</title>"
        };
        Some(
            FetchOutcome {
                network_error: false,
                status: 200,
                status_text: "OK".into(),
                response_type: "basic".into(),
                url: req.url,
                redirected: false,
                headers,
                body: source.into(),
            }
            .into(),
        )
    }
}

fn reports<E: ScriptEngine>(remote: bool) {
    let mut rt = runtime::<E>();
    let fetcher = Reporter::default();
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.set_fetch_handler(Box::new(fetcher.clone()));
    let origin = if remote {
        "https://other.test"
    } else {
        "https://parent.example.org"
    };
    rt.eval(&format!("var win=open('{origin}/trial-reply#secret')"))
        .unwrap();
    rt.run_event_loop(180).unwrap();
    check(&mut rt, "!win.closed");
    rt.run_event_loop(90).unwrap();
    let requests = fetcher.0.borrow();
    let mut properties = Vec::new();
    for req in requests.iter() {
        assert_eq!(req.url, format!("{origin}/receiver?one,two"));
        assert_eq!(req.origin, origin);
        assert_eq!(req.method, "POST");
        assert_eq!(req.credentials, "same-origin");
        assert_eq!(req.mode, "cors");
        assert_eq!(req.destination.as_str(), "report");
        assert!(req.headers.iter().any(
            |(k, v)| k.eq_ignore_ascii_case("content-type") && v == "application/reports+json"
        ));
        let value: serde_json::Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
        for report in value.as_array().unwrap() {
            assert_eq!(report["type"], "coop");
            assert_eq!(report["url"], format!("{origin}/trial-reply"));
            assert_eq!(report["body"]["effectivePolicy"], "same-origin");
            assert_eq!(report["body"]["disposition"], "reporting");
            assert!(!report.to_string().contains("#secret"));
            let body = &report["body"];
            if body["property"].is_string() {
                assert_eq!(body["type"], "access-to-opener");
                if remote {
                    assert!(body["openerURL"].is_null())
                } else {
                    assert_eq!(body["openerURL"], "https://parent.example.org/path/a")
                }
            } else {
                assert_eq!(body["type"], "navigation-to-response")
            }
            if remote {
                assert!(!report.to_string().contains("/path/a"))
            }
            properties.push(
                report["body"]["property"]
                    .as_str()
                    .unwrap_or("navigation")
                    .to_string(),
            );
        }
    }
    assert_eq!(properties, ["navigation", "blur", "closed"]);
}
fn local<E: ScriptEngine>() {
    reports::<E>(false)
}
fn remote<E: ScriptEngine>() {
    reports::<E>(true)
}
engines!(local);
engines!(remote);

fn directions<E: ScriptEngine>() {
    use script_runtime_api::{OpenerRelation::*, OpenerReportBody};
    let mut rt = runtime::<E>();
    let noticed = Rc::new(RefCell::new(Vec::new()));
    let log = noticed.clone();
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.set_opener_report_handler(move |report| {
        if let OpenerReportBody::Access(access) = report.body {
            log.borrow_mut().push(access)
        }
    });
    rt.set_fetch_handler(Box::new(Reporter::default()));
    rt.eval("var one=open('/trial-one#secret'), two=open('/trial-two')")
        .unwrap();
    rt.run_event_loop(180).unwrap();
    rt.eval("one.document.title; one.eval('opener.two.blur()')")
        .unwrap();
    rt.run_event_loop(90).unwrap();
    let accesses = noticed.borrow();
    assert_eq!(
        accesses.iter().map(|r| r.relation).collect::<Vec<_>>(),
        [ToOther, FromOther],
        "{accesses:?}"
    );
    assert_eq!(
        accesses[1].other.as_deref(),
        Some("https://parent.example.org/trial-one")
    );
    drop(accesses);
    noticed.borrow_mut().clear();
    rt.eval("one.eval(\"var inner=open('/plain#hide')\")")
        .unwrap();
    rt.run_event_loop(180).unwrap();
    rt.eval("one.eval(\"inner.blur();inner.eval('opener.focus()')\")")
        .unwrap();
    rt.run_event_loop(90).unwrap();
    let accesses = noticed.borrow();
    assert_eq!(
        accesses.iter().map(|r| r.relation).collect::<Vec<_>>(),
        [ToOpened, FromOpened],
        "{accesses:?}"
    );
    for r in accesses.iter() {
        assert_eq!(
            r.initial.as_deref(),
            Some("https://parent.example.org/plain")
        );
        assert_eq!(r.other, r.initial);
    }
}
engines!(directions);

fn sandbox_response<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.set_fetch_handler(Box::new(Reporter::default()));
    rt.collect_opened_windows();
    rt.eval(
        r#"
        function launch(extra, page) {
            const frame = document.createElement('iframe');
            frame.setAttribute('sandbox', 'allow-popups allow-scripts allow-same-origin ' + extra);
            document.body.appendChild(frame);
            return frame.contentWindow.eval("open('https://parent.example.org/" + page + "')");
        }
        var blocked = launch('', 'enforce');
        var allowed = launch('allow-popups-to-escape-sandbox', 'enforce');
        var trial = launch('', 'trial');
        var csp = open('/csp');
    "#,
    )
    .unwrap();
    let (blocked, _) = rt.take_opened_window().unwrap();
    let (escaped, _) = rt.take_opened_window().unwrap();
    let (trial, _) = rt.take_opened_window().unwrap();
    let (csp, _) = rt.take_opened_window().unwrap();
    rt.run_event_loop(200).unwrap();
    assert!(rt.presented_window(blocked).is_none());
    assert!(rt.presented_window(csp).is_none());
    assert_eq!(
        rt.presented_window(escaped).unwrap().2,
        "https://parent.example.org/enforce"
    );
    assert_eq!(
        rt.presented_window(trial).unwrap().2,
        "https://parent.example.org/trial"
    );
    check(
        &mut rt,
        "blocked.closed && allowed.closed && !trial.closed && csp.closed",
    );
}
engines!(sandbox_response);
