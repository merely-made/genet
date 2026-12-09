// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! CSS Font Loading: `document.fonts` holds the document's CSS-connected
//! faces and script-added ones, and `ready` settles once the document is
//! complete and nothing in the set is loading.

use script_engine_api::ScriptEngine;
use script_runtime_api::{
    NoScriptLoader, Runtime, StyleSheetHandler, StyleSheetMutationError, StyleSheetRule,
    StyleSheetRuleKind,
};

/// One sheet holding one `@font-face` rule, as a style engine reports it.
struct FontFaceSheet;
impl StyleSheetHandler for FontFaceSheet {
    fn sheet_count(&self) -> usize {
        1
    }
    fn rule_count(&self, sheet: usize) -> Option<usize> {
        (sheet == 0).then_some(1)
    }
    fn insert_rule(&self, _: usize, _: &str, _: usize) -> Result<usize, StyleSheetMutationError> {
        Err(StyleSheetMutationError::IndexSize)
    }
    fn delete_rule(&self, _: usize, _: usize) -> Result<(), StyleSheetMutationError> {
        Err(StyleSheetMutationError::IndexSize)
    }
    fn rule_by_key(&self, key: &str, path: &[usize]) -> Option<StyleSheetRule> {
        if key != "0" || path != [0] {
            return None;
        }
        let style = "font-family: 'Probe'; src: url(probe.woff); font-weight: 700";
        Some(StyleSheetRule {
            kind: StyleSheetRuleKind::FontFace,
            css_text: format!("@font-face {{ {style} }}"),
            selector_text: None,
            style_text: Some(style.into()),
            condition_text: None,
            name: None,
            key_text: None,
            child_count: 0,
        })
    }
}

fn text<E: ScriptEngine>(rt: &mut Runtime<E>, expression: &str) -> String {
    let value = rt.eval(expression).expect(expression);
    rt.value_to_string(&value).unwrap()
}

fn document_fonts_reflect_css_and_script_faces<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_stylesheet_handler(Box::new(FontFaceSheet));
    rt.parse_document_interleaved("<html><body></body></html>", &NoScriptLoader);
    assert_eq!(
        text(
            &mut rt,
            "var f = document.fonts; [f instanceof FontFaceSet, f === document.fonts, f.size, f.status, \
                        Array.from(f)[0].family, Array.from(f)[0].weight, f.check('10px Probe'), f.check('10px Other')].join()"
        ),
        "true,true,1,loaded,Probe,700,true,true",
    );
    assert_eq!(
        text(
            &mut rt,
            "var face = new FontFace('Bytes', new Uint8Array([0, 1, 0, 0, 0, 0])); f.add(face); \
                        [f.size, face.status, f.has(face), f.delete(face), f.size].join()"
        ),
        "2,loading,true,true,1",
    );
    // Keyword and calc sizes, quoted families holding commas.
    assert_eq!(
        text(
            &mut rt,
            "[f.check('medium Probe'), f.check('bold calc(2px + 1em)/1.2 Probe'), \
              f.check('12px \"A, B\", Probe'), new FontFace('Bad', 'garbage').status].join()"
        ),
        "true,true,true,error",
    );
    // A CSS-connected face keeps its identity across reads, and a slash
    // inside a math function is not the line-height separator.
    assert_eq!(
        text(
            &mut rt,
            "var a = Array.from(f)[0]; [a === Array.from(f)[0], f.has(a),               f.check('calc(10px/2) Probe')].join()"
        ),
        "true,true,true",
    );
    rt.eval("var log = []; document.fonts.ready.then(function(s){ log.push('ready:' + (s === document.fonts)); }); \
             face.loaded.then(function(){ log.push('bytes:' + face.status); }); \
             new FontFace('Junk', new ArrayBuffer(4)).loaded.catch(function(e){ log.push('junk:' + e.name); }); \
             new FontFace('Url', 'url(x.woff)').load().catch(function(e){ log.push(e.name); }); \
             try { document.fonts.check('Probe'); } catch (e) { log.push(e.name); }")
        .unwrap();
    rt.run_event_loop(10).unwrap();
    assert_eq!(
        text(&mut rt, "log.join()"),
        "SyntaxError,ready:true,bytes:loaded,junk:SyntaxError,NetworkError"
    );
}

macro_rules! engines {
    ($body:ident, $boa:ident, $nova:ident) => {
        #[test]
        fn $boa() {
            $body::<script_engine_boa::BoaEngine>();
        }
        #[cfg(target_pointer_width = "64")]
        #[test]
        fn $nova() {
            $body::<script_engine_nova::NovaEngine>();
        }
    };
}

engines!(
    document_fonts_reflect_css_and_script_faces,
    fonts_boa,
    fonts_nova
);
