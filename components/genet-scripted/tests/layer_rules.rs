#![cfg(feature = "livery")]

use genet_document_resources::ResourceResponseSnapshot;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

const PAGE: &str = "<!DOCTYPE html><style id=sheet>\
    @layer base, theme.dark;\
    @layer base { #a { color: rgb(1, 1, 1); order: 1 !important } }\
    @layer theme { @layer dark { #a { color: rgb(2, 2, 2); order: 2 !important } } }\
    @layer { p { z-index: 1 } }\
    </style><p id=a></p><script>\
    const sheet = document.getElementById('sheet').sheet, rules = sheet.cssRules;\
    const a = document.getElementById('a');\
    function seen() { const style = getComputedStyle(a); return style.color + ' ' + style.order; }\
    </script>";

fn console<E: ScriptEngine>(script: &str) -> Vec<String> {
    LiveryScriptedDocument::<E>::from_body_with_options(
        &format!("{PAGE}<script>{script}</script>"),
        ResourceResponseSnapshot::default(),
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .expect("load the document")
    .console()
}

fn scripts_see_layers<E: ScriptEngine>() {
    let script = "
        for (const rule of rules) {
            console.log([rule.constructor.name, rule.type, rule.name, rule.nameList?.join('+'), rule.cssRules?.length].join('|'));
        }
        const list = rules[0], block = rules[2], inner = block.cssRules[0];
        console.log([list, block].join('|') + ' ' + Object.isFrozen(list.nameList));
        console.log([list instanceof CSSGroupingRule, block instanceof CSSGroupingRule,
            Object.getPrototypeOf(CSSLayerBlockRule) === CSSGroupingRule,
            Object.getPrototypeOf(CSSLayerStatementRule) === CSSRule].join('|'));
        console.log([inner.name, inner.parentRule === block, inner.cssRules[0].selectorText].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "CSSLayerStatementRule|0||base+theme.dark|",
            "CSSLayerBlockRule|0|base||1",
            "CSSLayerBlockRule|0|theme||1",
            "CSSLayerBlockRule|0|||1",
            "[object CSSLayerStatementRule]|[object CSSLayerBlockRule] true",
            "false|true|true|true",
            "dark|true|#a",
        ]
    );
}

fn the_order_of_layers_follows_the_rules<E: ScriptEngine>() {
    let script = "
        const seen_now = [seen()];
        function change(run) { run(); seen_now.push(seen()); }
        change(() => sheet.insertRule('@layer theme, base;', 0));
        change(() => sheet.deleteRule(0));
        change(() => rules[2].insertRule('#a { color: rgb(3, 3, 3) }', 0));
        change(() => sheet.insertRule('#a { color: rgb(4, 4, 4) }', rules.length));
        change(() => a.setAttribute('style', 'order: 5 !important'));
        change(() => a.setAttribute('style', 'color: revert-layer; order: 6'));
        for (const line of seen_now) console.log(line);
    ";
    assert_eq!(
        console::<E>(script),
        [
            "rgb(2, 2, 2) 1",
            "rgb(1, 1, 1) 2",
            "rgb(2, 2, 2) 1",
            "rgb(3, 3, 3) 1",
            "rgb(4, 4, 4) 1",
            "rgb(4, 4, 4) 5",
            "rgb(4, 4, 4) 1",
        ]
    );
}

macro_rules! backend {
    ($name:ident, $engine:ty) => {
        mod $name {
            #[test]
            fn scripts_see_layers() {
                super::scripts_see_layers::<$engine>();
            }

            #[test]
            fn the_order_of_layers_follows_the_rules() {
                super::the_order_of_layers_follows_the_rules::<$engine>();
            }
        }
    };
}

backend!(boa, script_engine_boa::BoaEngine);
#[cfg(all(genet_vano, target_pointer_width = "64"))]
backend!(nova, script_engine_nova::NovaEngine);
