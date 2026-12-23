use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchOutcome, NoScriptLoader, Runtime, ScriptResourceLoader};

const XHTML: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head>
    <script><![CDATA[ window.ran = 1 < 2; ]]></script></head><body><P/><p>text</p></body></html>"#;

const INSTRUCTIONS: &str = r#"<?xml-stylesheet href="none.css"?>
    <html xmlns="http://www.w3.org/1999/xhtml"><head/><body><?go now?><P/></body></html>"#;

const FAILING: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><script>
    __refreshNamedProperties = () => { throw new Error('broken'); };</script></head><body><P/></body></html>"#;

struct Documents;

impl ScriptResourceLoader for Documents {
    fn load(&self, _url: &str) -> Option<String> {
        None
    }

    fn load_document(&self, url: &str) -> Option<FetchOutcome> {
        let (kind, body) = match url.rsplit('/').next()? {
            "xhtml" => ("application/xhtml+xml", XHTML),
            "instructions" => ("application/xhtml+xml", INSTRUCTIONS),
            "failing" => ("application/xhtml+xml", FAILING),
            "xml" => ("text/xml", "<Root><child/></Root>"),
            "svg" => (
                "image/svg+xml",
                r#"<svg xmlns="http://www.w3.org/2000/svg"><rect/></svg>"#,
            ),
            "broken" => ("text/xml", "<Root><a></b></Root>"),
            _ => return None,
        };
        Some(FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".into(),
            response_type: "basic".into(),
            url: url.into(),
            redirected: false,
            headers: vec![("Content-Type".into(), kind.into())],
            body: body.as_bytes().to_vec(),
        })
    }
}

fn runtime<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://xml.test/start").unwrap();
    rt.set_script_resource_loader(Box::new(Documents));
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt.eval(source).expect("evaluate");
    rt.value_to_string(&value).expect("string")
}

const SHAPE: &str =
    "[document.contentType, document.readyState, document.documentElement.localName,
    document.documentElement.children.length, String(window.ran)].join('|')";

fn frames_hold_xml_documents<E: ScriptEngine>() {
    for (page, sandbox, expected) in [
        ("xhtml", "", "application/xhtml+xml|html|2|P|true|load"),
        (
            "xhtml",
            "allow-same-origin",
            "application/xhtml+xml|html|2|P|undefined|load",
        ),
        (
            "instructions",
            "",
            "application/xhtml+xml|html|2|P|undefined|load",
        ),
        (
            "failing",
            "",
            "application/xhtml+xml|html|2|P|undefined|load",
        ),
        ("xml", "", "text/xml|Root|1|child|undefined|load"),
        ("svg", "", "image/svg+xml|svg|1|rect|undefined|load"),
        ("broken", "", "text/xml|html|1|parsererror|undefined|load"),
    ] {
        let mut rt = runtime::<E>();
        rt.eval(&format!(
            "var seen = 'none', frame = document.createElement('iframe');
             if ('{sandbox}') frame.setAttribute('sandbox', '{sandbox}');
             frame.onload = () => {{ seen = 'load'; }};
             frame.src = 'https://xml.test/{page}';
             document.body.appendChild(frame);"
        ))
        .unwrap();
        rt.run_event_loop(100).unwrap();
        let shape = "var d = frame.contentDocument, root = d.documentElement;
            [d.contentType, root.localName, root.children.length,
             (d.body || root).firstElementChild.localName, String(frame.contentWindow.ran), seen].join('|')";
        assert_eq!(read(&mut rt, shape), expected, "{page} {sandbox}");
    }
}

fn navigation_replaces_the_page_with_an_xml_document<E: ScriptEngine>() {
    for (page, expected) in [
        ("xhtml", "application/xhtml+xml|complete|html|2|true"),
        ("svg", "image/svg+xml|complete|svg|1|undefined"),
    ] {
        let mut rt = runtime::<E>();
        rt.eval(&format!("location.href = 'https://xml.test/{page}'"))
            .unwrap();
        rt.run_event_loop(100).unwrap();
        assert_eq!(read(&mut rt, SHAPE), expected, "{page}");
    }
}

fn the_markup_stream_stays_closed_to_scripts<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.eval("location.href = 'https://xml.test/xhtml'").unwrap();
    rt.run_event_loop(100).unwrap();
    let probe = "['open', 'write', 'writeln', 'close'].map(name => {
        try { document[name](''); return 'ran'; } catch (error) { return error.name; }
    }).join('|') + '|' + document.querySelectorAll('p').length";
    let refused = "InvalidStateError|InvalidStateError|InvalidStateError|InvalidStateError|1";
    assert_eq!(read(&mut rt, probe), refused);
}

macro_rules! on_engine {
    ($module:ident, $engine:ty) => {
        mod $module {
            #[test]
            fn frames_hold_xml_documents() {
                super::frames_hold_xml_documents::<$engine>();
            }
            #[test]
            fn navigation_replaces_the_page_with_an_xml_document() {
                super::navigation_replaces_the_page_with_an_xml_document::<$engine>();
            }
            #[test]
            fn the_markup_stream_stays_closed_to_scripts() {
                super::the_markup_stream_stays_closed_to_scripts::<$engine>();
            }
        }
    };
}

on_engine!(boa, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
on_engine!(nova, script_engine_nova::NovaEngine);
