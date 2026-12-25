#![cfg(feature = "livery")]

use genet_document_resources::ResourceResponseSnapshot;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn console<E: ScriptEngine>(script: &str) -> Vec<String> {
    let page = format!(
        "<!DOCTYPE html><style>\
         @supports (color: red) and (not (foo: bar)) {{ #a {{ color: rgb(1, 2, 3) }} }}\
         @supports (foo:bar) {{ #a {{ color: rgb(4, 5, 6) }} }}\
         @media all {{ }}\
         @media not all {{ }}\
         @container box (width > 1px) {{ }}\
         </style><p id=a></p><script>\
         const rules = document.styleSheets[0].cssRules;\
         const target = document.getElementById('a');\
         {script}</script>"
    );
    LiveryScriptedDocument::<E>::from_body_with_options(
        &page,
        ResourceResponseSnapshot::default(),
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .expect("load the document")
    .console()
}

fn a_supports_rule_is_a_condition_rule<E: ScriptEngine>() {
    let script = "
        for (const rule of rules) {
            console.log([rule.constructor.name, rule.type, rule.conditionText, rule.matches].join('|'));
        }
        const rule = rules[0];
        console.log([CSSSupportsRule, CSSConditionRule, CSSGroupingRule, CSSRule].map(type => rule instanceof type).join('|'));
        console.log([Object.getPrototypeOf(CSSSupportsRule) === CSSConditionRule,
            Object.getPrototypeOf(CSSConditionRule) === CSSGroupingRule, CSSRule.SUPPORTS_RULE,
            Object.prototype.toString.call(rule)].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "CSSSupportsRule|12|(color: red) and (not (foo: bar))|true",
            "CSSSupportsRule|12|(foo:bar)|false",
            "CSSMediaRule|4|all|true",
            "CSSMediaRule|4|not all|false",
            "CSSContainerRule|17|box (width > 1px)|",
            "true|true|true|true",
            "true|true|12|[object CSSSupportsRule]",
        ]
    );
}

fn only_rules_that_hold_reach_the_page<E: ScriptEngine>() {
    let script = "
        const color = () => getComputedStyle(target).color;
        const colors = [color()];
        rules[1].insertRule('#a { color: rgb(7, 8, 9) }', 1);
        colors.push(color());
        rules[0].insertRule('#a { color: rgb(7, 8, 9) }', 1);
        colors.push(color(), rules[0].cssRules.length, rules[1].cssRules.length);
        console.log(colors.join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        ["rgb(1, 2, 3)|rgb(1, 2, 3)|rgb(7, 8, 9)|2|2"]
    );
}

fn css_supports_takes_a_condition_or_a_declaration<E: ScriptEngine>() {
    let script = "
        const conditions = ['(color: red)', 'color: red', '(color: red) and (color: blue)', 'not (foobar)',
            'color: anything var(--foo)', 'foo: bar', 'width: blah', '--foo: blah', 'margin: 1px 2px',
            'selector(a > b)', 'selector(:foo)', 'unicode-range: inherit', ''];
        console.log(conditions.map(condition => Number(CSS.supports(condition))).join(''));
        const declarations = [['color', 'red'], ['  color  ', 'red'], ['color', '  red  '], ['margin', '1px 2px'],
            ['foo', 'bar'], ['--foo', 'bar'], ['color', 'red !important'], ['unicode-range', 'U+0-7F']];
        console.log(declarations.map(([name, value]) => Number(CSS.supports(name, value))).join(''));
        try { CSS.supports(); } catch (error) { console.log(error.name); }
    ";
    assert_eq!(
        console::<E>(script),
        ["1111100111000", "10110100", "TypeError"]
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
    a_supports_rule_is_a_condition_rule,
    only_rules_that_hold_reach_the_page,
    css_supports_takes_a_condition_or_a_declaration,
);
