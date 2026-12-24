#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const GENTIUM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/GentiumPlus-R.woff");

fn console<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut resources = ResourceResponseSnapshot::default();
    for (path, bytes, kind) in [
        ("square.ttf", AHEM, "font/ttf"),
        ("book.woff", GENTIUM, "font/woff"),
    ] {
        let url = format!("https://example.test/{path}");
        let response = ResourceResponse::new(url.clone(), bytes.to_vec());
        resources.insert(url, response.with_content_type(kind));
    }
    LiveryScriptedDocument::<E>::from_body_with_options(
        source,
        resources,
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .expect("load the document")
    .console()
}

fn a_live_page_matches_the_declared_family_and_weight<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><style>
        @font-face { font-family: Declared; src: url(square.ttf); font-display: block }
        @font-face { font-family: Declared; src: url(book.woff); font-weight: bold }
        span { font: 40px Declared, monospace }
        </style><span>iiii</span><br><span style="font-weight: bold">iiii</span><script>
        addEventListener('load', () => {
            const [regular, bold] = [...document.querySelectorAll('span')]
                .map(span => span.getBoundingClientRect().width);
            console.log(regular + '|' + (bold > 20 && bold < 60));
        });
        </script>"#;
    assert_eq!(console::<E>(source), ["160|true"]);
}

fn oblique_text_slants_the_normal_face_before_it_takes_an_italic_one<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><style>
        @font-face { font-family: Both; src: url(square.ttf) }
        @font-face { font-family: Both; src: url(book.woff); font-style: italic }
        @font-face { font-family: Italic; src: url(square.ttf); font-style: italic }
        span { font: 40px monospace }
        </style><span style="font-family: Both; font-style: oblique">iiii</span><br>
        <span style="font-family: Both; font-style: oblique 5deg">iiii</span><br>
        <span style="font-family: Italic; font-style: oblique">iiii</span><script>
        addEventListener('load', () => {
            console.log([...document.querySelectorAll('span')]
                .map(span => span.getBoundingClientRect().width).join());
        });
        </script>"#;
    assert_eq!(console::<E>(source), ["160,160,160"]);
}

fn rules_changed_by_script_change_the_fonts<E: ScriptEngine>() {
    let source = r#"<!DOCTYPE html><style>
        @font-face { font-family: First; src: url(square.ttf) }
        span { font: 40px Second, First }
        </style><span>ii</span><script>
        addEventListener('load', () => {
            const sheet = document.styleSheets[0];
            const wide = () => document.querySelector('span').getBoundingClientRect().width === 80;
            const seen = [wide()];
            sheet.deleteRule(0);
            seen.push(wide());
            sheet.insertRule('@font-face { font-family: Second; src: url(square.ttf) }', 0);
            seen.push(wide());
            console.log(seen.join('|'));
        });
        </script>"#;
    assert_eq!(console::<E>(source), ["true|false|true"]);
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
    a_live_page_matches_the_declared_family_and_weight,
    oblique_text_slants_the_normal_face_before_it_takes_an_italic_one,
    rules_changed_by_script_change_the_fonts,
);
