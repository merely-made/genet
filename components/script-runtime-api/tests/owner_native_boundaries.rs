// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;
use std::rc::Rc;

use genet_scripted_dom::NodeId;
use script_engine_api::ScriptEngine;
use script_runtime_api::{CookieProvider, NoScriptLoader, Runtime};

fn runtime<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.test/index.html").unwrap();
    rt.parse_document_interleaved(
        "<body><p id=keep>caller</p><iframe id=frame></iframe></body>",
        &NoScriptLoader,
    );
    rt.run_event_loop(20).unwrap();
    rt.eval("var child=document.getElementById('frame').contentWindow;")
        .unwrap();
    rt
}

/// Two boundaries that used to answer the same way and no longer do. A borrowed
/// *stream* (`document.open`/`write`/`close`) still refuses: a stream belongs to
/// the callback realm's own arena. A borrowed `contentWindow` getter does not,
/// because the owner-resolved accessor knows which document contains the
/// element - and HTML parents the nested context in *that* document's browsing
/// context, not in the realm whose script read the property.
fn borrowed_document_stream_refuses_without_mutation<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.eval(r#"
        child.document.body.innerHTML='<p id=childKeep>child</p>';
        var before=document.documentElement.outerHTML;
        var childBefore=child.document.documentElement.outerHTML;
        for (var op of ['open','write','close']) {
            var refused=false;
            try { Document.prototype[op].call(child.document, '<p>unexpected</p>'); }
            catch(e) { refused=String(e).indexOf('owning document realm')>=0; }
            if (!refused) throw new Error('foreign stream did not refuse '+op);
            if (document.documentElement.outerHTML!==before || child.document.documentElement.outerHTML!==childBefore)
                throw new Error('foreign stream mutated a document '+op);
        }
        var frame=child.document.createElement('iframe');
        child.document.body.appendChild(frame);
        var getWindow=Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype,'contentWindow').get;
        var borrowed=getWindow.call(frame);
        if(!borrowed) throw new Error('borrowed frame getter returned no window');
        if(borrowed.parent!==child) throw new Error('borrowed frame getter parented the context in the caller');
        if(child.length!==1||window.length!==1) throw new Error('borrowed frame getter miscounted a browsing context');
    "#).unwrap();
}

struct ParentCookies(Rc<RefCell<Vec<String>>>);

impl CookieProvider for ParentCookies {
    fn get_cookies(&self) -> String {
        "parent=1".to_owned()
    }

    fn set_cookie(&self, value: &str) {
        self.0.borrow_mut().push(value.to_owned());
    }
}

fn borrowed_document_metadata_reads_the_document_realm<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    let written = Rc::new(RefCell::new(Vec::new()));
    rt.set_cookie_provider(Box::new(ParentCookies(written.clone())));
    rt.set_document_response_headers(vec![(
        "Last-Modified".to_owned(),
        "Sun, 06 Nov 1994 08:49:37 GMT".to_owned(),
    )]);
    rt.eval(r#"
        function from(object, name, doc) {
            return Object.getOwnPropertyDescriptor(object, name).get.call(doc);
        }
        function check(condition, name) { if (!condition) throw new Error(name); }
        var local = Document.prototype, foreign = child.Document.prototype;
        var childDocument = child.document;
        check(from(local, 'URL', childDocument) === 'about:blank', 'child URL');
        check(from(foreign, 'documentURI', document) === 'https://parent.test/index.html', 'parent URL');
        check(from(local, 'domain', childDocument) === 'parent.test', 'inherited child domain');
        var detached = new Document();
        for (var doc of [document, childDocument, detached]) {
            var descriptor = Object.getOwnPropertyDescriptor(doc, 'location');
            check(descriptor && !descriptor.configurable && typeof descriptor.set === 'function', 'unforgeable location');
        }
        check(from(document, 'location', childDocument) === child.location, 'child location');
        check(from(childDocument, 'location', detached) === null, 'detached location');
        var cannotForward = false;
        try { detached.location = '#nowhere'; } catch (error) { cannotForward = error instanceof TypeError; }
        check(cannotForward, 'detached location assignment');
        check(from(local, 'defaultView', childDocument) === child, 'child view');
        check(from(foreign, 'defaultView', document) === window, 'parent view');
        check(from(local, 'cookie', childDocument) === '', 'child cookie');
        check(from(foreign, 'cookie', document) === 'parent=1', 'parent cookie');
        Object.getOwnPropertyDescriptor(local, 'cookie').set.call(childDocument, 'child=1');
        Object.getOwnPropertyDescriptor(foreign, 'cookie').set.call(document, 'borrowed=1');
        var modified = from(foreign, 'lastModified', document);
        var parts = /^(\d\d)\/(\d\d)\/(\d{4}) (\d\d):(\d\d):(\d\d)$/.exec(modified);
        var timestamp = new Date(+parts[3], parts[1] - 1, +parts[2], +parts[4], +parts[5], +parts[6]).getTime();
        check(timestamp === 784111777000, 'parent Last-Modified header');
        childDocument.open();
        check(from(local, 'readyState', childDocument) === 'loading', 'child parser readiness');
        check(from(foreign, 'readyState', document) === 'complete', 'parent parser readiness');
        childDocument.close();
    "#).unwrap();
    assert_eq!(&*written.borrow(), &["borrowed=1"]);
}

fn adopted_scroll_targets_storage_owner<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.eval("var node=document.createElement('div'); child.document.body.appendChild(node); node.scrollIntoView();").unwrap();
    let raw = rt.eval("String(__nodeRawId(node.__ref))").unwrap();
    let node = NodeId::from_raw(rt.value_to_string(&raw).unwrap().parse().unwrap());
    let realm = rt.frame_realms(rt.top_realm())[0].1;
    assert_eq!(rt.host().borrow().scroll_into_view, None);
    assert_eq!(
        rt.host_in_realm(realm).unwrap().borrow().scroll_into_view,
        Some(node)
    );
}

fn public_child_bootstrap_resolves_its_registered_host<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    let realm = rt
        .create_child_realm(script_runtime_api::HostState::default())
        .unwrap();
    let value = rt.eval_in_realm(realm,
        "var node=document.createElement('div'); document.appendChild(node); document.firstChild===node && node.ownerDocument===document"
    ).unwrap();
    assert_eq!(rt.value_to_string(&value).unwrap(), "true");
}

macro_rules! backend {
    ($module:ident,$engine:ty) => {
        mod $module {
            #[test]
            fn public_child_bootstrap() {
                super::public_child_bootstrap_resolves_its_registered_host::<$engine>();
            }
            #[test]
            fn borrowed_document_stream() {
                super::borrowed_document_stream_refuses_without_mutation::<$engine>();
            }
            #[test]
            fn borrowed_document_metadata() {
                super::borrowed_document_metadata_reads_the_document_realm::<$engine>();
            }
            #[test]
            fn adopted_scroll_owner() {
                super::adopted_scroll_targets_storage_owner::<$engine>();
            }
        }
    };
}
backend!(boa, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
backend!(nova, script_engine_nova::NovaEngine);
