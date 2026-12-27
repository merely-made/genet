#![cfg(feature = "livery")]

use genet_document_resources::ResourceResponseSnapshot;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn open<E: ScriptEngine>(html: &str) -> LiveryScriptedDocument<E> {
    let mut doc = LiveryScriptedDocument::<E>::from_body_with_options(
        html,
        ResourceResponseSnapshot::default(),
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .unwrap();
    for time in [16.0, 32.0, 48.0] {
        doc.frame(800, 600);
        doc.pump(time);
    }
    doc
}

fn window_focus<E: ScriptEngine>() {
    let mut doc = open::<E>(r#"<!doctype html><iframe srcdoc="<input id=field>"></iframe>"#);
    doc.evaluate(
        r#"
        var log=[], child=frames[0], field=child.document.querySelector('input');
        field.focus();
        for (let type of ['blur','focus','focusin','focusout','change','keydown']) {
            field.addEventListener(type,e=>log.push(type));
        }
        for (let type of ['blur','focus']) child.addEventListener(type,e=>log.push(type+' window'));
        function state() {
            return [document.hasFocus(), child.document.hasFocus(), child.document.activeElement.id,
                    field.value, log.splice(0).join('/')].join(' ');
        }
    "#,
    )
    .unwrap();
    assert!(doc.host_editable_focus());
    assert!(doc.host_text_input("insert", "x", "insertText"));
    doc.set_window_focus(false);
    doc.set_window_focus(false);
    assert!(!doc.host_editable_focus());
    assert!(!doc.dispatch_host_key("x", true, false, false, false, false, false));
    assert!(!doc.host_text_input("insert", "y", "insertText"));
    assert!(!doc.move_host_focus(false));
    assert_eq!(
        doc.evaluate_to_string("state()").unwrap(),
        "false false field x change/blur/focusout/blur window"
    );
    doc.set_window_focus(true);
    doc.set_window_focus(true);
    assert!(doc.host_editable_focus());
    assert_eq!(
        doc.evaluate_to_string("state()").unwrap(),
        "true true field x focus window/focus/focusin"
    );
}

fn overtaken_focus<E: ScriptEngine>() {
    let mut doc =
        open::<E>(r#"<!doctype html><input><button></button><iframe srcdoc="<input>"></iframe>"#);
    assert_eq!(
        doc.evaluate_to_string(
            r#"
        var target = document.querySelector('button'), source = document.querySelector('input'),
            child = frames[0].document, inner = child.querySelector('input'), log = [];
        source.focus();
        source.onblur = () => inner.focus();
        target.onfocus = () => log.push('wrong');
        inner.onfocus = () => log.push('inner');
        target.focus();
        [document.activeElement.localName, child.activeElement.localName, log.join('/')].join(' ')
    "#
        )
        .unwrap(),
        "iframe input inner"
    );
}

macro_rules! cases {
    ($engine:ty) => {
        #[test]
        fn host_window_focus_keeps_the_child_field() {
            super::window_focus::<$engine>();
        }
        #[test]
        fn nested_focus_overtakes_a_change_in_another_document() {
            super::overtaken_focus::<$engine>();
        }
    };
}

mod boa {
    cases!(script_engine_boa::BoaEngine);
}

#[cfg(all(genet_vano, target_pointer_width = "64"))]
mod vano {
    cases!(script_engine_nova::NovaEngine);
}
