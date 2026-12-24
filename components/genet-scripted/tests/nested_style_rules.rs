#![cfg(feature = "livery")]

use genet_document_resources::{ResourceFetcher, ResourceLimits};
use genet_livery::Device;
use genet_scripted::LiveryCssom;
use genet_static_dom::StaticDocument;
use script_engine_boa::BoaEngine;
use script_runtime_api::Runtime;

fn run(html: &str, sheet: &str, script: &str) -> Vec<String> {
    let mut runtime = Runtime::<BoaEngine>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(html));
    LiveryCssom::install(&mut runtime, &[sheet], Device::screen(800.0, 600.0));
    runtime.eval(script).expect("CSSOM script");
    let console = runtime.host().borrow().console.clone();
    console
}

#[test]
fn nested_rules_are_visible_and_mutable_through_the_cssom() {
    let console = run(
        "<html><body><div class='card'><b id='title'></b></div></body></html>",
        ".card { color: red; & b { color: blue; } @media screen { opacity: 0.5; } }",
        "var rule = document.styleSheets[0].cssRules[0];\
         var color = function() { return getComputedStyle(title).color; };\
         console.log(rule.cssRules.length + '|' + rule.cssRules[0].selectorText + '|' + color());\
         console.log(rule.cssRules[1].cssRules[0].constructor.name + '|' +\
           (rule.cssRules[0].parentRule === rule));\
         console.log(rule.insertRule('b { color: green; }', 1) + '|' + color());\
         rule.cssRules[1].style.color = 'black';\
         console.log(color());\
         rule.cssRules[1].selectorText = '& i';\
         console.log(color());\
         rule.deleteRule(0);\
         console.log(rule.cssRules.length + '|' + color());\
         try { rule.insertRule('@import \"a.css\";', 0); } catch (e) { console.log(e.name); }\
         try { rule.deleteRule(9); } catch (e) { console.log(e.name); }",
    );
    assert_eq!(
        console,
        [
            "2|& b|rgb(0, 0, 255)",
            "CSSNestedDeclarations|true",
            "1|rgb(0, 128, 0)",
            "rgb(0, 0, 0)",
            "rgb(0, 0, 255)",
            "2|rgb(255, 0, 0)",
            "HierarchyRequestError",
            "IndexSizeError",
        ]
    );
}

#[test]
fn has_selectors_follow_script_changes_and_answer_queries() {
    let console = run(
        "<html><body><section id='outer'><p id='inner'></p></section></body></html>",
        "section { color: red; } section:has(> p.on) { color: blue; }",
        "var color = function() { return getComputedStyle(outer).color; };\
         console.log(color());\
         inner.className = 'on';\
         console.log(color() + '|' + document.querySelectorAll('section:has(.on)').length);\
         inner.remove();\
         console.log(color() + '|' + outer.matches(':has(p)'));",
    );
    assert_eq!(
        console,
        [
            "rgb(255, 0, 0)",
            "rgb(0, 0, 255)|1",
            "rgb(255, 0, 0)|false"
        ]
    );
}

#[test]
fn counter_style_rules_expose_their_descriptors() {
    let console = run(
        "<html><body></body></html>",
        "@counter-style box { system: cyclic; symbols: a b; suffix: '; '; speak-as: auto; }",
        "var rule = document.styleSheets[0].cssRules[0];\
         console.log(rule.type + '|' + rule.constructor.name + '|' + rule.name);\
         console.log(rule.system + '|' + rule.symbols + '|' + rule.suffix + '|' +\
           rule.speakAs + '|' + rule.range);",
    );
    assert_eq!(
        console,
        [
            "11|CSSCounterStyleRule|box",
            "cyclic|a b|\"; \"|auto|",
        ]
    );
}

#[test]
fn style_elements_and_rule_lists_reach_nested_rules() {
    let mut runtime = Runtime::<BoaEngine>::new().expect("runtime");
    let page = StaticDocument::parse(
        "<html><head><style id=first>p { top: 0 }</style>\
         <style id=second>.a { & b { color: blue } } .c { left: 0 }</style></head>\
         <body><p id=other></p></body></html>",
    );
    runtime.load_dom(&page);
    LiveryCssom::install_live(
        &mut runtime,
        NoFetch,
        "https://example.test/",
        ResourceLimits::default(),
        Device::screen(800.0, 600.0),
    );
    runtime
        .eval(
            "var get = function(id) { return document.getElementById(id); };\
             var [one, two] = document.styleSheets;\
             console.log((get('first').sheet === one) + '|' + (get('second').sheet === two));\
             var [outer, last] = get('second').sheet.cssRules;\
             console.log(outer.cssRules[0].cssText + '|' + last.selectorText);\
             get('second').remove();\
             console.log(get('first').sheet === document.styleSheets[0]);\
             console.log(document.createElement('style').sheet);",
        )
        .expect("CSSOM script");
    assert_eq!(
        runtime.host().borrow().console,
        ["true|true", "& b { color: blue; }|.c", "true", "null"]
    );
}

struct NoFetch;

impl ResourceFetcher for NoFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }
}
