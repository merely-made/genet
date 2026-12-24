#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");

fn console<E: ScriptEngine>(script: &str) -> Vec<String> {
    let url = "https://example.test/square.ttf".to_owned();
    let response = ResourceResponse::new(url.clone(), AHEM.to_vec());
    let mut resources = ResourceResponseSnapshot::default();
    resources.insert(url, response.with_content_type("font/ttf"));
    let source = format!(
        "<!DOCTYPE html><style>\
         @font-face {{ font-family: First; src: url(https://example.test/square.ttf) }}\
         @font-face {{}}\
         span {{ font: 40px Second, monospace }}</style><span>ii</span><script>\
         addEventListener('load', () => {{\
         const rule = document.styleSheets[0].cssRules[0], style = rule.style;\
         {script} }});</script>"
    );
    LiveryScriptedDocument::<E>::from_body_with_options(
        &source,
        resources,
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .expect("load the document")
    .console()
}

fn a_rule_reads_its_descriptors<E: ScriptEngine>() {
    let seen = console::<E>(
        "console.log([rule, style, style === rule.style, style.parentRule === rule].join('|'));\
         console.log([style.length, style[0], style.item(1), style.item(2) === '', style[2]].join('|'));\
         console.log([style.src, style.fontFamily, style.getPropertyValue('FONT-FAMILY')].join('|'));\
         console.log([style.unicodeRange === '', 'unicode-range' in style, 'color' in style].join('|'));\
         const bare = document.styleSheets[0].cssRules[1];\
         console.log([bare.cssText, bare.style.length, bare.style.cssText === ''].join('|'));\
         try { CSSFontFaceDescriptors.prototype.src } catch (error) { console.log(error.name) }\
         try { new CSSFontFaceDescriptors } catch (error) { console.log(error.name) }",
    );
    assert_eq!(
        seen,
        [
            "[object CSSFontFaceRule]|[object CSSFontFaceDescriptors]|true|true",
            "2|font-family|src|true|",
            "url(\"https://example.test/square.ttf\")|First|First",
            "true|true|false",
            "@font-face { }|0|true",
            "TypeError",
            "TypeError",
        ]
    );
}

fn a_rule_takes_only_descriptors_that_parse<E: ScriptEngine>() {
    let seen = console::<E>(
        "const show = () => console.log([style.fontWeight, style.fontStretch, style.fontWidth,\
           style.fontStyle, style.length].join('|'));\
         style.fontWeight = '100 900'; style.fontWidth = 'condensed'; style['font-style'] = 'oblique 10deg';\
         show();\
         style.fontWeight = '2000'; style.fontStyle = 'italic; src: url(x)';\
         style.setProperty('font-weight', '300', 'important'); style.setProperty('color', 'red');\
         show();\
         style.fontWeight = ''; style.fontStyle = null;\
         console.log(style.removeProperty('font-stretch'));\
         show();\
         rule.style = 'font-family: Other; src: local(x), url(y.woff2) format(\"woff2\"); font-weight: x';\
         console.log(rule.cssText);",
    );
    assert_eq!(
        seen,
        [
            "100 900|condensed|condensed|oblique 10deg|5",
            "100 900|condensed|condensed|oblique 10deg|5",
            "condensed",
            "||||2",
            "@font-face { font-family: Other; src: local(\"x\"), url(\"y.woff2\") format(\"woff2\"); }",
        ]
    );
}

fn a_changed_descriptor_changes_the_page<E: ScriptEngine>() {
    let seen = console::<E>(
        "const wide = () => document.querySelector('span').getBoundingClientRect().width === 80;\
         const seen = [wide()];\
         style.fontFamily = 'Second'; seen.push(wide());\
         style.unicodeRange = 'U+41-5A'; seen.push(wide());\
         style.unicodeRange = ''; seen.push(wide());\
         style.sizeAdjust = '50%'; seen.push(document.querySelector('span').getBoundingClientRect().width);\
         console.log(seen.join('|'));",
    );
    assert_eq!(seen, ["false|true|false|true|40"]);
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
    a_rule_reads_its_descriptors,
    a_rule_takes_only_descriptors_that_parse,
    a_changed_descriptor_changes_the_page,
);
