#![cfg(feature = "livery")]

use genet_document_resources::{ResourceResponse, ResourceResponseSnapshot};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn console<E: ScriptEngine>(source: &str, content_type: &str) -> Vec<String> {
    let mut resources = ResourceResponseSnapshot::default();
    for (path, body, kind) in [
        ("prolog.css", "html { z-index: 3 }", "text/css"),
        ("linked.js", "console.log('linked')", "text/javascript"),
    ] {
        let url = format!("https://example.test/{path}");
        let response = ResourceResponse::new(url.clone(), body.as_bytes().to_vec());
        resources.insert(url, response.with_content_type(kind));
    }
    let options = ScriptedDocumentOptions {
        content_type: Some(content_type.into()),
        ..Default::default()
    };
    LiveryScriptedDocument::<E>::from_body_with_options(
        source,
        resources,
        "https://example.test/page",
        options,
    )
    .expect("load the document")
    .console()
}

fn the_content_type_picks_the_parser<E: ScriptEngine>() {
    let source = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><DIV/><script>
        console.log([document.contentType, document.body.firstChild.localName,
            document.body.firstChild.childNodes.length].join('|'));
    </script></body></html>"#;
    assert_eq!(console::<E>(source, "text/html"), ["text/html|div|1"]);
    for kind in ["application/xhtml+xml", "text/xml", "image/svg+xml"] {
        assert_eq!(console::<E>(source, kind), [format!("{kind}|DIV|0")]);
    }
}

fn a_prolog_instruction_loads_its_sheet_before_the_first_script<E: ScriptEngine>() {
    let source = r#"<?xml-stylesheet type="text/css" href="prolog.css"?>
        <html xmlns="http://www.w3.org/1999/xhtml"><head><script><![CDATA[
            var instruction = document.firstChild;
            console.log(getComputedStyle(document.documentElement).zIndex);
            console.log(instruction.sheet === document.styleSheets[0] &&
                instruction.sheet.ownerNode === instruction);
            console.log(instruction.sheet.href);
            instruction.data = 'href="none.css" type="text/plain"';
            console.log(instruction.sheet + '|' + document.styleSheets.length);
        ]]></script></head></html>"#;
    assert_eq!(
        console::<E>(source, "application/xhtml+xml"),
        ["3", "true", "https://example.test/prolog.css", "null|0"]
    );
}

fn a_script_can_add_and_move_a_prolog_instruction<E: ScriptEngine>() {
    let source = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><script><![CDATA[
            const root = document.documentElement;
            const report = () => console.log(getComputedStyle(root).zIndex + '|' +
                document.styleSheets.length + '|' + (instruction.sheet !== null));
            const instruction = document.createProcessingInstruction(
                'xml-stylesheet', 'href="prolog.css" type="text/css"');
            report();
            document.insertBefore(instruction, root);
            report();
            document.appendChild(instruction);
            report();
            root.appendChild(instruction);
            report();
        ]]></script></head></html>"#;
    assert_eq!(
        console::<E>(source, "application/xhtml+xml"),
        ["auto|0|false", "3|1|true", "auto|0|false", "auto|0|false"]
    );
}

fn comments_hide_styles_and_scripts<E: ScriptEngine>() {
    let source = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head>
        <style><!-- html { z-index: 1 } --></style>
        <style><![CDATA[ html { z-index: 2 } ]]></style>
        <style media="print">html { z-index: 4 }</style>
        <script><!-- console.log('hidden') --></script>
        <script>console.log(getComputedStyle(document.documentElement).zIndex)</script>
        </head></html>"#;
    assert_eq!(console::<E>(source, "application/xhtml+xml"), ["2"]);
}

fn type_selectors_keep_their_case_in_xml<E: ScriptEngine>() {
    let source = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head>
        <style>DIV { z-index: 1 } div { z-index: 2 } DiV { z-index: 3 }</style></head>
        <body><div></div><DIV></DIV><script>
            console.log(['div', 'DIV'].map(name => [...document.querySelectorAll(name)]
                .map(element => getComputedStyle(element).zIndex)).join('|'));
        </script></body></html>"#;
    assert_eq!(console::<E>(source, "application/xhtml+xml"), ["2|1"]);
    assert_eq!(console::<E>(source, "text/html"), ["3,3|3,3"]);
}

fn svg_scripts_run_and_the_markup_stream_is_closed<E: ScriptEngine>() {
    let source = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:x="http://www.w3.org/1999/xlink">
        <script href="linked.js"/><script x:href="linked.js"/><script src="linked.js"/>
        <script>
            for (const call of ['open', 'close', 'write']) {
                try { document[call](''); } catch (error) { console.log(error.name); }
            }
        </script></svg>"#;
    assert_eq!(
        console::<E>(source, "image/svg+xml"),
        [
            "linked",
            "linked",
            "InvalidStateError",
            "InvalidStateError",
            "InvalidStateError"
        ]
    );
}

fn a_fatal_error_keeps_the_page_and_shows_a_message<E: ScriptEngine>() {
    let source = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>kept</p><script>
        addEventListener('load', () => console.log([
            document.querySelector('p').textContent,
            document.getElementsByTagName('parsererror').length].join('|')));
    </script><b></i></body></html>"#;
    assert_eq!(console::<E>(source, "application/xhtml+xml"), ["kept|1"]);
}

fn instructions_are_not_elements<E: ScriptEngine>() {
    let source = r#"<?one?><html xmlns="http://www.w3.org/1999/xhtml"><head><style>
        p:only-child { z-index: 5 } p + b { z-index: 6 }</style></head>
        <body><i><?two?><p/><?three?></i><p/><?four?><b/><script><![CDATA[
            const count = path => document.evaluate(path, document, null, 1, null).numberValue;
            const index = selector => getComputedStyle(document.querySelector(selector)).zIndex;
            console.log([document.querySelectorAll('*').length, index('i > :first-child'),
                index('b'), count("count(//processing-instruction('two'))"),
                count("count(//processing-instruction())"),
                count("count(//node()[name() = 'three'])")].join('|'));
        ]]></script></body></html>"#;
    assert_eq!(
        console::<E>(source, "application/xhtml+xml"),
        ["9|5|6|1|4|1"]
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
    the_content_type_picks_the_parser,
    a_prolog_instruction_loads_its_sheet_before_the_first_script,
    a_script_can_add_and_move_a_prolog_instruction,
    comments_hide_styles_and_scripts,
    type_selectors_keep_their_case_in_xml,
    svg_scripts_run_and_the_markup_stream_is_closed,
    a_fatal_error_keeps_the_page_and_shows_a_message,
    instructions_are_not_elements,
);
