#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn console<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut resources = ResourceResponseSnapshot::default();
    for (requested, answered, body) in [
        ("moved.css", "elsewhere/final.css", "p { z-index: 1 }"),
        ("other.css", "other.css", "p { z-index: 2 }"),
    ] {
        let url = |path: &str| format!("https://example.test/{path}");
        let response = ResourceResponse::new(url(answered), body.as_bytes().to_vec());
        resources.insert(url(requested), response.with_content_type("text/css"));
    }
    let mut document = LiveryScriptedDocument::<E>::from_body_with_options(
        source,
        resources,
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .expect("load the document");
    for turn in 0..4 {
        document.pump(f64::from(turn) * 16.0);
    }
    document.console()
}

fn a_sheet_reports_the_address_it_was_asked_for<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><link rel="stylesheet" href="moved.css"><p></p><script>
        console.log(document.styleSheets[0].href);
        console.log(getComputedStyle(document.querySelector('p')).zIndex);
        </script>"#;
    assert_eq!(
        console::<E>(source),
        ["https://example.test/moved.css", "1"]
    );
}

fn alternate_sheets_do_not_apply<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><link rel="stylesheet" href="moved.css">
        <link rel="Stylesheet ALTERNATE" title="other" href="other.css"><p></p><script>
        console.log(getComputedStyle(document.querySelector('p')).zIndex);
        </script>"#;
    assert_eq!(console::<E>(source), ["1"]);
}

fn a_child_document_follows_the_same_type_and_media_rules<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><iframe srcdoc="<style>p { z-index: 1 }</style>
        <style type='text/plain'>p { z-index: 2 }</style>
        <style media='print'>p { z-index: 3 }</style><p></p>"></iframe><script>
        addEventListener('load', () => {
            const view = frames[0];
            console.log(view.getComputedStyle(view.document.querySelector('p')).zIndex);
        });
        </script>"#;
    assert_eq!(console::<E>(source), ["1"]);
}

macro_rules! on_both_engines {
    ($($name:ident),+ $(,)?) => {
        mod bole {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_boa::BoaEngine>();
            })+
        }

        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod vano {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_nova::NovaEngine>();
            })+
        }
    };
}

on_both_engines!(
    a_sheet_reports_the_address_it_was_asked_for,
    alternate_sheets_do_not_apply,
    a_child_document_follows_the_same_type_and_media_rules,
);
