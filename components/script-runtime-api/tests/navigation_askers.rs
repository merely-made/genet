use std::cell::RefCell;
use std::rc::Rc;

use genet_host_api::{Asker, Destination};
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    DocumentAnswer, FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime,
};

const START: &str = "https://site.test/dir/start?q#part";

#[derive(Clone, Default)]
struct Network(Rc<RefCell<Vec<FetchRequest>>>);

impl Network {
    fn asked(&self) -> Vec<FetchRequest> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

impl FetchHandler for Network {
    fn fetch_document(&self, request: FetchRequest) -> Option<DocumentAnswer> {
        let page = match request.url.rsplit('/').next() {
            Some("nest") => "<iframe src=inner></iframe><iframe src=/nest></iframe>",
            Some("inner") => "<p id=inner>inner</p>",
            _ => "<p>page</p>",
        };
        let url = request.url.clone();
        self.0.borrow_mut().push(request);
        let was_sent_back = url.ends_with("/returned");
        let referrer = was_sent_back.then(|| "https://site.test/".to_owned());
        let outcome = FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".into(),
            response_type: "basic".into(),
            url,
            redirected: false,
            headers: vec![("content-type".into(), "text/html".into())],
            body: page.into(),
        };
        Some(DocumentAnswer { outcome, referrer })
    }
}

fn open<E: ScriptEngine>(html: &str, asker: Asker) -> (Runtime<E>, Network) {
    let network = Network::default();
    let mut runtime = Runtime::<E>::new().unwrap();
    runtime.set_base_url(START).unwrap();
    runtime.set_asker(asker);
    runtime.set_fetch_handler(Box::new(network.clone()));
    runtime.parse_document_interleaved(html, &NoScriptLoader);
    runtime.run_event_loop(100).unwrap();
    (runtime, network)
}

fn run<E: ScriptEngine>(runtime: &mut Runtime<E>, script: &str) {
    runtime.eval(script).unwrap();
    runtime.run_event_loop(200).unwrap();
}

fn read<E: ScriptEngine>(runtime: &mut Runtime<E>, script: &str) -> String {
    let value = runtime.eval(script).unwrap();
    runtime.value_to_string(&value).unwrap()
}

fn from_elsewhere() -> Asker {
    Asker {
        origin: "https://other.test".into(),
        referrer: "https://other.test/list".into(),
        referrer_policy: "unsafe-url".into(),
        user_activation: true,
    }
}

fn links_and_forms_name_their_page<E: ScriptEngine>() {
    let own = "https://site.test/dir/start?q#part";
    for (page, script, method, policy, shown) in [
        (
            "",
            "location.href = '/a'",
            "GET",
            "",
            "https://site.test/dir/start?q",
        ),
        (
            "<a href=/a>a</a>",
            "document.links[0].click()",
            "GET",
            "",
            "https://site.test/dir/start?q",
        ),
        (
            "<meta name=referrer content=origin><a href=/a>a</a>",
            "document.links[0].click()",
            "GET",
            "origin",
            "https://site.test/",
        ),
        (
            "<meta name=referrer content=origin><a href=/a referrerpolicy=Unsafe-URL>a</a>",
            "document.links[0].click()",
            "GET",
            "unsafe-url",
            "https://site.test/dir/start?q",
        ),
        (
            "<a href=/a rel='nofollow noreferrer' referrerpolicy=origin>a</a>",
            "document.links[0].click()",
            "GET",
            "no-referrer",
            "",
        ),
        (
            "<meta name=referrer content=never><form method=post action=/a></form>",
            "document.forms[0].submit()",
            "POST",
            "no-referrer",
            "",
        ),
        (
            "<form action=/a><input name=x value=1></form>",
            "document.forms[0].submit()",
            "GET",
            "",
            "https://site.test/dir/start?q",
        ),
    ] {
        let (mut runtime, network) = open::<E>(page, Asker::default());
        run(&mut runtime, script);
        let asked = network.asked();
        assert_eq!(asked.len(), 1, "{page} {script}");
        let request = &asked[0];
        assert_eq!(request.method, method);
        assert_eq!(request.mode, "navigate");
        assert_eq!(request.credentials, "include");
        assert_eq!(request.destination, Destination::Document);
        assert_eq!(request.origin, "https://site.test");
        assert_eq!(request.referrer, own);
        assert_eq!(request.referrer_policy, policy, "{page}");
        assert_eq!(read(&mut runtime, "document.referrer"), shown, "{page}");
    }
}

fn a_page_keeps_its_first_asker<E: ScriptEngine>() {
    let first = from_elsewhere();
    let (mut runtime, network) = open::<E>("<p>start</p>", first.clone());
    assert_eq!(
        read(&mut runtime, "document.referrer"),
        "https://other.test/list"
    );
    run(&mut runtime, "history.pushState(1, '', 'pushed')");
    run(&mut runtime, "location.href = '/next'");
    assert_eq!(network.asked()[0].referrer, "https://site.test/dir/pushed");
    assert_eq!(read(&mut runtime, "history.length"), "3");

    run(&mut runtime, "location.reload()");
    let again = network.asked();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].origin, "https://site.test");
    assert_eq!(again[0].referrer, "https://site.test/dir/pushed");
    assert_eq!(read(&mut runtime, "history.length"), "3");

    for steps in ["-1", "1", "-2"] {
        run(&mut runtime, &format!("history.go({steps})"));
        let asked = network.asked();
        assert_eq!(asked.len(), 1, "{steps}");
        let referrer = read(&mut runtime, "document.referrer");
        if steps == "1" {
            assert_eq!(asked[0].origin, "https://site.test");
            assert_eq!(referrer, "https://site.test/dir/pushed");
        } else {
            assert_eq!(asked[0].origin, first.origin, "{steps}");
            assert_eq!(asked[0].referrer, first.referrer);
            assert_eq!(asked[0].referrer_policy, first.referrer_policy);
            assert_eq!(referrer, "https://other.test/list");
        }
    }
    assert_eq!(read(&mut runtime, "location.href"), START);
    run(&mut runtime, "location.reload()");
    assert_eq!(network.asked()[0].origin, first.origin);
    assert_eq!(read(&mut runtime, "history.length"), "3");
}

fn frames_at_every_depth_name_their_parent<E: ScriptEngine>() {
    let (mut runtime, network) = open::<E>(
        "<meta name=referrer content=unsafe-url><iframe name=f src=/nest></iframe>",
        from_elsewhere(),
    );
    runtime.run_event_loop(200).unwrap();
    let asked = network.asked();
    let seen: Vec<_> = asked
        .iter()
        .map(|request| {
            (
                request.url.as_str(),
                request.referrer.as_str(),
                request.destination,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("https://site.test/nest", START, Destination::Iframe),
            (
                "https://site.test/inner",
                "https://site.test/nest",
                Destination::Iframe
            ),
        ]
    );
    assert_eq!(
        read(&mut runtime, "frames[0].document.referrer"),
        "https://site.test/dir/start?q"
    );
    assert_eq!(
        read(&mut runtime, "frames[0][0].document.referrer"),
        "https://site.test/nest"
    );
    assert_eq!(
        read(&mut runtime, "frames[0][1].location.href"),
        "about:blank"
    );

    run(
        &mut runtime,
        "document.querySelector('iframe').src = location.pathname + '?q#other'",
    );
    assert!(network.asked().is_empty(), "a page cannot be its own frame");
    run(
        &mut runtime,
        "document.querySelector('iframe').src = '/inner'",
    );
    let asked = network.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].referrer_policy, "unsafe-url");
    run(
        &mut runtime,
        "document.querySelector('iframe').src = '/returned'",
    );
    assert_eq!(network.asked()[0].referrer, START);
    assert_eq!(
        read(&mut runtime, "frames[0].document.referrer"),
        "https://site.test/"
    );
    run(
        &mut runtime,
        "var link = document.createElement('a');
         link.href = 'https://other.test/inner';
         link.target = 'f';
         document.body.appendChild(link);
         link.click();",
    );
    let asked = network.asked();
    assert_eq!(asked[0].destination, Destination::Iframe);
    assert_eq!(asked[0].origin, "https://site.test");
    assert_eq!(asked[0].referrer, START);
}

fn documents_without_a_request_of_their_own<E: ScriptEngine>() {
    let (mut runtime, _) = open::<E>(
        "<iframe></iframe><iframe srcdoc=x></iframe>",
        from_elsewhere(),
    );
    for (document, referrer) in [
        ("frames[0].document", "https://site.test/dir/start?q#part"),
        ("frames[1].document", ""),
        ("new DOMParser().parseFromString('', 'text/html')", ""),
        ("document.implementation.createHTMLDocument()", ""),
    ] {
        assert_eq!(
            read(&mut runtime, &format!("{document}.referrer")),
            referrer,
            "{document}"
        );
    }
}

macro_rules! on {
    ($name:ident, $engine:ty) => {
        mod $name {
            #[test]
            fn links_and_forms_name_their_page() {
                super::links_and_forms_name_their_page::<$engine>();
            }
            #[test]
            fn a_page_keeps_its_first_asker() {
                super::a_page_keeps_its_first_asker::<$engine>();
            }
            #[test]
            fn frames_at_every_depth_name_their_parent() {
                super::frames_at_every_depth_name_their_parent::<$engine>();
            }
            #[test]
            fn documents_without_a_request_of_their_own() {
                super::documents_without_a_request_of_their_own::<$engine>();
            }
        }
    };
}
on!(boa, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
on!(nova, script_engine_nova::NovaEngine);
