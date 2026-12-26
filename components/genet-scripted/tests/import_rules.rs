#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

const PAGE: &str = "<!DOCTYPE html><style id=sheet>\
    @layer base;\
    @import url(theme.css) layer(theme) supports(display: grid) screen;\
    @import \"plain.css\" layer;\
    @layer base { #a { order: 1 !important; z-index: 1 } }\
    </style><p id=a style='position: relative'></p><script>\
    const sheet = document.getElementById('sheet').sheet, rules = sheet.cssRules;\
    const a = document.getElementById('a'), theme = rules[1], child = theme.styleSheet;\
    function seen() {\
        const style = getComputedStyle(a);\
        return [style.color, style.order, style.zIndex].join(' ');\
    }\
    function name(run) { try { return String(run()); } catch (error) { return error.name; } }\
    </script>";

const SHEETS: [(&str, &str); 2] = [
    (
        "https://example.test/theme.css",
        "@layer dark, light;\
         @layer light { #a { color: rgb(2, 2, 2); order: 2 } }\
         #a { color: rgb(3, 3, 3); order: 3 !important }",
    ),
    (
        "https://example.test/plain.css",
        "#a { color: rgb(4, 4, 4); z-index: 4 }",
    ),
];

fn console<E: ScriptEngine>(script: &str) -> Vec<String> {
    let mut snapshot = ResourceResponseSnapshot::default();
    for (url, sheet) in SHEETS {
        let sheet = sheet.as_bytes().to_vec();
        let response = ResourceResponse::new(url, sheet).with_content_type("text/css");
        snapshot.insert(url, response);
    }
    LiveryScriptedDocument::<E>::from_body_with_options(
        &format!("{PAGE}<script>{script}</script>"),
        snapshot,
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .expect("load the document")
    .console()
}

/// The lines are Chromium's.
fn scripts_see_the_parts_of_an_import<E: ScriptEngine>() {
    let script = "
        for (const rule of rules) {
            console.log([rule.constructor.name, rule.type, rule.href, rule.layerName === null, rule.layerName,
                rule.supportsText === null, rule.supportsText, rule.media?.mediaText,
                rule.styleSheet?.cssRules.length].join('|'));
        }
        console.log(theme.cssText);
        console.log(rules[2].cssText);
        console.log([child.ownerRule === theme, child.ownerNode === null, theme.parentRule === null,
             theme.parentStyleSheet === sheet, theme instanceof CSSGroupingRule].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "CSSLayerStatementRule|0||false||false|||",
            "CSSImportRule|3|theme.css|false|theme|false|display: grid|screen|3",
            "CSSImportRule|3|plain.css|false||true|||1",
            "CSSLayerBlockRule|0||false||false|||",
            "@import url(\"theme.css\") layer(theme) supports(display: grid) screen;",
            "@import url(\"plain.css\") layer;",
            "true|true|true|true|false",
        ]
    );
}

/// The lines are Chromium's.
fn an_edited_import_counts_at_once<E: ScriptEngine>() {
    let script = "
        const lines = [seen()];
        function change(run) { lines.push(name(run) + ' ' + seen()); }
        change(() => theme.media.mediaText = 'print');
        change(() => theme.media.mediaText = '');
        change(() => sheet.insertRule('@layer base, unnamed;', 0));
        change(() => sheet.deleteRule(0));
        change(() => sheet.deleteRule(2));
        change(() => child.insertRule('@layer dark { #a { color: rgb(6, 6, 6) } }', 0));
        change(() => child.deleteRule(3));
        change(() => sheet.insertRule('@import \"late.css\";', rules.length));
        change(() => sheet.insertRule('@import late.css;', 1));
        change(() => sheet.insertRule('@import \"early.css\" layer(x) print', 1));
        change(() => rules[3].insertRule('@import \"inner.css\";', 0));
        lines.push([rules.length, rules[1].cssText, rules[2] === theme, theme.styleSheet === child,
            child.ownerRule === theme].join('|'));
        change(() => sheet.deleteRule(2));
        for (const line of lines) console.log(line);
    ";
    assert_eq!(
        console::<E>(script),
        [
            "rgb(4, 4, 4) 1 4",
            "print rgb(4, 4, 4) 1 4",
            " rgb(4, 4, 4) 1 4",
            "0 rgb(4, 4, 4) 1 4",
            "undefined rgb(4, 4, 4) 1 4",
            "undefined rgb(3, 3, 3) 1 1",
            "0 rgb(3, 3, 3) 1 1",
            "undefined rgb(2, 2, 2) 1 1",
            "HierarchyRequestError rgb(2, 2, 2) 1 1",
            "SyntaxError rgb(2, 2, 2) 1 1",
            "1 rgb(2, 2, 2) 1 1",
            "HierarchyRequestError rgb(2, 2, 2) 1 1",
            "4|@import url(\"early.css\") layer(x) print;|true|true|true",
            "undefined rgb(0, 0, 0) 1 1",
        ]
    );
}

macro_rules! backend {
    ($name:ident, $engine:ty) => {
        mod $name {
            #[test]
            fn scripts_see_the_parts_of_an_import() {
                super::scripts_see_the_parts_of_an_import::<$engine>();
            }

            #[test]
            fn an_edited_import_counts_at_once() {
                super::an_edited_import_counts_at_once::<$engine>();
            }
        }
    };
}

backend!(boa, script_engine_boa::BoaEngine);
#[cfg(all(genet_vano, target_pointer_width = "64"))]
backend!(nova, script_engine_nova::NovaEngine);
