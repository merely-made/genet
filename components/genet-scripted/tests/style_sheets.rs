#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

const HELPERS: &str = "<script>
    const styled = (id, name) => getComputedStyle(document.getElementById(id))[name];
    const log = (...values) => console.log(values.join('|'));
    const at = id => document.getElementById(id);
    </script>";

fn console<E: ScriptEngine>(files: &[(&str, &str)], body: &str) -> Vec<String> {
    let mut resources = ResourceResponseSnapshot::default();
    for (path, text) in files {
        let url = format!("https://example.test/{path}");
        let response = ResourceResponse::new(&url, text.as_bytes().to_vec());
        resources.insert(&url, response.with_content_type("text/css"));
    }
    let mut document = LiveryScriptedDocument::<E>::from_body_with_options(
        &format!("<!DOCTYPE html>{HELPERS}{body}"),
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

fn imported_sheets_are_reached_through_their_rule<E: ScriptEngine>() {
    let files = [
        (
            "main.css",
            "@import 'theme.css' layer(theme); p { left: 1px }",
        ),
        (
            "theme.css",
            "@import url(base.css) layer; p { left: 2px; top: 2px }",
        ),
        ("base.css", "p { top: 3px; bottom: 3px }"),
    ];
    let page = "<link id=link rel=stylesheet href=main.css title=main>
        <style id=style>p { right: 4px }</style><p id=p></p><script>
        const offsets = () => ['left', 'top', 'bottom', 'right'].map(name => styled('p', name)).join();
        const sheet = at('link').sheet, rule = sheet.cssRules[0], theme = rule.styleSheet;
        const inner = theme.cssRules[0], base = inner.styleSheet;
        log([...document.styleSheets].map(sheet => sheet.ownerNode.id), sheet.title, sheet.href,
            sheet === document.styleSheets[0], sheet.ownerNode === at('link'));
        log(theme.href, theme.ownerNode, theme.ownerRule === rule, theme.parentStyleSheet === sheet,
            theme.media === rule.media, theme.title);
        log(base.href, base.ownerRule === inner, base.parentStyleSheet === theme, base.cssRules[0].cssText);
        log(offsets());
        base.cssRules[0].style.bottom = '5px';
        theme.insertRule('p { top: 6px }', 2);
        log(offsets());
        theme.disabled = true;
        log(theme.disabled, offsets());
        rule.media = 'print';
        log(theme.media, rule.cssText, offsets());
        theme.media.mediaText = '';
        sheet.deleteRule(0);
        log(offsets(), theme.cssRules.length, theme.ownerRule === rule, theme.parentStyleSheet);
        theme.insertRule('p { left: 7px !important }', 1);
        log(offsets(), theme.cssRules.length);
        </script>";
    assert_eq!(
        console::<E>(&files, page),
        [
            "link,style|main|https://example.test/main.css|true|true",
            "https://example.test/theme.css||true|true|true|",
            "https://example.test/base.css|true|true|p { top: 3px; bottom: 3px; }",
            "1px,2px,3px,4px",
            "1px,6px,5px,4px",
            "true|1px,6px,5px,4px",
            "print|@import url(\"theme.css\") layer(theme) print;|1px,auto,auto,4px",
            "1px,auto,auto,4px|3|true|",
            "1px,auto,auto,4px|4",
        ]
    );
}

fn sheets_are_switched_off_and_on<E: ScriptEngine>() {
    let page = "<style id=style media=screen title=t>b { left: 1px } @media (min-width: 1px) { b { top: 2px } }</style>
        <b id=b></b><script>
        const element = at('style'), sheet = element.sheet;
        const offsets = () => styled('b', 'left') + styled('b', 'top');
        sheet.disabled = true;
        log(offsets(), element.disabled, document.styleSheets.length);
        element.disabled = false;
        log(offsets(), sheet.disabled);
        sheet.media.mediaText = 'print';
        log(offsets(), element.media, sheet.media);
        sheet.media.appendMedium('screen');
        log(offsets(), sheet.media);
        sheet.insertRule('b { left: 3px }', 1);
        element.media = 'screen, tv';
        log(offsets(), element.sheet === sheet, sheet.cssRules.length, sheet.media);
        element.media = 'print';
        log(offsets(), element.sheet === sheet, sheet.media);
        element.removeAttribute('media');
        log(offsets(), sheet.media.length);
        sheet.cssRules[2].media.mediaText = 'foo bar';
        log(offsets(), sheet.cssRules[2].conditionText);
        element.type = 'text/plain';
        log(offsets(), element.sheet, document.styleSheets.length, sheet.ownerNode, sheet.cssRules.length);
        element.type = '';
        log(offsets(), element.sheet === sheet, element.sheet.cssRules.length);
        </script>";
    assert_eq!(
        console::<E>(&[], page),
        [
            "autoauto|true|1",
            "1px2px|false",
            "autoauto|screen|print",
            "1px2px|print, screen",
            "3px2px|true|3|screen, tv",
            "autoauto|true|print",
            "3px2px|0",
            "3pxauto|not all",
            "autoauto||0||3",
            "1px2px|false|2",
        ]
    );
}

fn a_sheet_follows_its_element<E: ScriptEngine>() {
    let page = "<style id=style>b { left: 1px }</style><b id=b></b><script>
        const element = at('style'), old = element.sheet, rule = old.cssRules[0];
        const left = () => styled('b', 'left');
        rule.style.left = '2px';
        log(left(), element.textContent, rule.cssText);
        element.textContent = 'b { left: 3px }';
        log(left(), element.sheet === old, old.ownerNode, rule.parentStyleSheet === old, rule.cssText);
        rule.style.left = '4px';
        old.insertRule('b { left: 5px !important }', 1);
        log(left(), old.cssRules.length, rule.style.left);
        element.remove();
        log(left(), element.sheet, document.styleSheets.length);
        document.head.append(element);
        log(left(), element.sheet.cssRules.length, element.sheet.ownerNode === element);
        const made = document.createElement('style');
        log(made.sheet, made.disabled);
        made.append('b { left: 6px }');
        document.body.append(made);
        log(left(), made.sheet.cssRules.length, document.styleSheets[1] === made.sheet);
        </script>";
    assert_eq!(
        console::<E>(&[], page),
        [
            "2px|b { left: 1px }|b { left: 2px; }",
            "3px|false||true|b { left: 2px; }",
            "3px|2|4px",
            "auto||0",
            "3px|1|true",
            "|false",
            "6px|1|true",
        ]
    );
}

fn shadow_trees_have_their_own_sheets<E: ScriptEngine>() {
    let page = "<style title=t></style><div id=host><template shadowrootmode=open><style id=inner title=t>
        :host { left: 1px } b { top: 1px }</style><b></b></template></div><script>
        const root = at('host').shadowRoot, sheets = root.styleSheets;
        log(document.styleSheets.length, sheets.length, sheets === root.styleSheets,
            sheets[0] === root.getElementById('inner').sheet, document.styleSheets[0].title, sheets[0].title);
        sheets[0].cssRules[0].selectorText = ':host(div)';
        sheets[0].cssRules[0].style.left = '2px';
        sheets[0].insertRule('b { top: 3px }', 2);
        log(styled('host', 'left'), getComputedStyle(root.querySelector('b')).top);
        root.append(document.createElement('style'));
        log(sheets.length, sheets.item(1).ownerNode === root.lastChild);
        root.replaceChildren();
        log(sheets.length, styled('host', 'left'));
        </script>";
    assert_eq!(
        console::<E>(&[], page),
        ["1|1|true|true|t|", "2px|3px", "2|true", "0|auto"]
    );
}

fn deleted_rules_style_nothing<E: ScriptEngine>() {
    let page = "<style id=style>@layer a, b; @layer b { p { left: 1px } } @layer a { p { left: 2px; top: 2px } }
        @media screen { p { right: 3px; & b { left: 3px } } }</style><p id=p><b id=b></b></p><script>
        const sheet = at('style').sheet, rules = sheet.cssRules;
        const offsets = () => ['left', 'top', 'right'].map(name => styled('p', name)) + ' ' + styled('b', 'left');
        log(offsets());
        const media = rules[3], p = media.cssRules[0], b = p.cssRules[0];
        media.deleteRule(0);
        b.style.left = '9px';
        log(offsets(), p.cssText.replace(/\\s+/g, ' '), b.parentStyleSheet);
        media.insertRule(p.cssText, 0);
        log(offsets(), media.cssRules[0] === p);
        const order = rules[0];
        sheet.deleteRule(0);
        sheet.insertRule('@layer b, a;', 0);
        log(offsets(), order.nameList, rules[0].nameList);
        sheet.deleteRule(2);
        log(offsets(), rules.length);
        </script>";
    assert_eq!(
        console::<E>(&[], page),
        [
            "1px,2px,3px 3px",
            "1px,2px,auto auto|p { right: 3px; & b { left: 9px; } }|",
            "1px,2px,3px 9px|false",
            "2px,2px,3px 9px|a,b|b,a",
            "1px,auto,3px 9px|3",
        ]
    );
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
    imported_sheets_are_reached_through_their_rule,
    sheets_are_switched_off_and_on,
    a_sheet_follows_its_element,
    shadow_trees_have_their_own_sheets,
    deleted_rules_style_nothing,
);
