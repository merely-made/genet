use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    InlineStyleHandler, InlineStyleValueResult, Runtime, StyleSheetHandler, StyleSheetMutationError,
    StyleSheetRule, StyleSheetRuleKind,
};

struct PairStyle;
impl InlineStyleHandler for PairStyle {
    fn canonicalize(&self, property: &str, value: &str) -> InlineStyleValueResult {
        if property == "pair" && value == "left right" {
            InlineStyleValueResult::Expanded(vec![
                ("pair-first".into(), "left".into()),
                ("pair-second".into(), "right".into()),
            ])
        } else {
            InlineStyleValueResult::PassThrough
        }
    }

    fn shorthands(&self) -> Vec<(String, Vec<String>)> {
        vec![(
            "pair".into(),
            vec!["pair-first".into(), "pair-second".into()],
        )]
    }

    fn reconstruct_shorthand(
        &self,
        property: &str,
        components: &[(String, String)],
    ) -> Option<String> {
        if property == "pair"
            && components.len() == 2
            && components[0].0 == "pair-first"
            && components[0].1 == "left"
            && components[1].0 == "pair-second"
            && components[1].1 == "right"
        {
            Some("left right".into())
        } else {
            None
        }
    }
}

struct RetainedRule;
impl StyleSheetHandler for RetainedRule {
    fn sheet_count(&self) -> usize { 1 }
    fn rule_count(&self, sheet: usize) -> Option<usize> { (sheet == 0).then_some(1) }
    fn insert_rule(&self, _: usize, _: &str, _: usize) -> Result<usize, StyleSheetMutationError> {
        Err(StyleSheetMutationError::IndexSize)
    }
    fn delete_rule(&self, _: usize, _: usize) -> Result<(), StyleSheetMutationError> {
        Err(StyleSheetMutationError::IndexSize)
    }
    fn rule_by_key(&self, key: &str, path: &[usize]) -> Option<StyleSheetRule> {
        if key != "0" || path != [0] { return None; }
        let style = "color: red; color: blue !important; color: green; --Tone: one; --tone: two; pair-first: keep !important; pair: left right";
        Some(StyleSheetRule {
            kind: StyleSheetRuleKind::Style,
            css_text: format!(".target {{ {style} }}"),
            selector_text: Some(".target".into()),
            style_text: Some(style.into()),
            condition_text: None,
            conditions: Vec::new(),
            name: None,
            key_text: None,
            child_count: 0,
        })
    }
}

fn retained_rule_declarations<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_inline_style_handler(Box::new(PairStyle));
    rt.set_stylesheet_handler(Box::new(RetainedRule));
    rt.eval(r#"
        var s = document.styleSheets[0].cssRules[0].style;
        console.log([s.length, s.item(0), s.item(1), s.item(2), s.item(3), s.item(4)].join('|'));
        console.log([s.getPropertyValue('color'), s.getPropertyPriority('color'), s.getPropertyValue('--Tone'), s.getPropertyValue('--tone')].join('|'));
        console.log([s.getPropertyValue('pair-first'), s.getPropertyPriority('pair-first'), s.getPropertyValue('pair-second'), s.getPropertyValue('pair')].join('|'));
    "#).expect("retained rule script");
    assert_eq!(rt.host().borrow().console, vec![
        "5|color|--Tone|--tone|pair-first|pair-second",
        "blue|important|one|two",
        "keep|important|right|",
    ]);
}

fn declaration_lists<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body><div id='d'></div></body></html>"));
    rt.eval(r#"
        var d = document.getElementById('d');
        d.setAttribute('style', '--Theme: "a;b:c" !important; content: "x;y:z"; background-image: url("data:image/svg+xml;a:b"); c\\6flor: blue');
        var s = d.style;
        console.log([s.length, s.item(0), s.item(1), s.item(2), s.item(3)].join('|'));
        console.log([s.getPropertyValue('--Theme'), s.getPropertyPriority('--Theme'), s.getPropertyValue('--theme'), s.getPropertyValue('content'), s.color].join('|'));
        console.log(s.getPropertyValue('background-image'));
        s.cssText = '--MiX: url("data:a;b") !important; content: "v;:w"; width: 1px ! important; --semi: a\\;b';
        console.log([s.length, s.item(0), s.item(1), s.item(2), s.item(3)].join('|'));
        console.log([s.getPropertyValue('--MiX'), s.getPropertyPriority('--MiX'), s.getPropertyValue('content'), s.getPropertyPriority('width'), s.getPropertyValue('--semi')].join('|'));
        console.log(s.cssText);
        s.setProperty('--MiX', 'Case', 'IMPORTANT');
        console.log([s.getPropertyValue('--MiX'), s.getPropertyPriority('--MiX'), s.item(0)].join('|'));
        s.setProperty('width', '2px', 'nonsense');
        console.log(s.getPropertyValue('width'));
    "#).expect("declaration script");
    assert_eq!(rt.host().borrow().console, vec![
        "4|--Theme|content|background-image|color",
        "\"a;b:c\"|important||\"x;y:z\"|blue",
        "url(\"data:image/svg+xml;a:b\")",
        "4|--MiX|content|width|--semi",
        "url(\"data:a;b\")|important|\"v;:w\"|important|a\\;b",
        "--MiX: url(\"data:a;b\") !important; content: \"v;:w\"; width: 1px !important; --semi: a\\;b;",
        "Case|important|--MiX",
        "1px",
    ]);
}

fn a_malformed_property_list_changes_nothing<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='d' style='color: red'></div></body></html>",
    ));
    rt.eval(
        r#"
        var d = document.getElementById('d'), native = globalThis.__styleProperties;
        globalThis.__styleProperties = function() { return 'color\\q\tlonghand\t'; };
        var threw = false;
        try { d.style.setProperty('color', 'blue'); } catch (e) { threw = e instanceof TypeError; }
        globalThis.__styleProperties = native;
        console.log([threw, d.getAttribute('style')].join('|'));
        d.style.setProperty('color', 'blue');
        console.log(d.getAttribute('style'));
    "#,
    )
    .expect("malformed record script");
    assert_eq!(
        rt.host().borrow().console,
        ["true|color: red", "color: blue;"]
    );
}

fn a_shorthand_of_the_host_is_written_whole<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='d'></div></body></html>",
    ));
    rt.set_inline_style_handler(Box::new(PairStyle));
    rt.eval(
        r#"
        var d = document.getElementById('d'), s = d.style;
        function log() { console.log([d.getAttribute('style'), s.length, s.getPropertyValue('pair')].join('|')); }
        s.cssText = 'color: red; pair: left right';
        log();
        s.setProperty('pair-second', 'other');
        log();
        s.setProperty('pair', 'left right', 'important');
        log();
        console.log(s.getPropertyPriority('pair') + s.getPropertyPriority('color'));
        console.log(s.removeProperty('pair'));
        log();
        s.setProperty('--quoted', '"tab\\9 and \\\\"');
        console.log([d.getAttribute('style'), s.getPropertyValue('--quoted')].join('|'));
    "#,
    )
    .expect("shorthand script");
    assert_eq!(
        rt.host().borrow().console,
        [
            "color: red; pair: left right;|3|left right",
            "color: red; pair-first: left; pair-second: other;|3|",
            "color: red; pair: left right !important;|3|left right",
            "important",
            "left right",
            "color: red;|1|",
            r#"color: red; --quoted: "tab\9 and \\";|"tab\9 and \\""#,
        ]
    );
}

#[test]
fn declaration_lists_on_boa() {
    declaration_lists::<script_engine_boa::BoaEngine>();
    retained_rule_declarations::<script_engine_boa::BoaEngine>();
    a_malformed_property_list_changes_nothing::<script_engine_boa::BoaEngine>();
    a_shorthand_of_the_host_is_written_whole::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn declaration_lists_on_nova() {
    declaration_lists::<script_engine_nova::NovaEngine>();
    retained_rule_declarations::<script_engine_nova::NovaEngine>();
    a_malformed_property_list_changes_nothing::<script_engine_nova::NovaEngine>();
    a_shorthand_of_the_host_is_written_whole::<script_engine_nova::NovaEngine>();
}
