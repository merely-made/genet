#[allow(dead_code)]
#[path = "support/sheets.rs"]
mod sheets;

use script_engine_api::ScriptEngine;
use sheets::{Sheets, ask, check, page};

const EVERY_KIND: &str = r#"
    @layer a, b.c;
    @media (min-width: 10px) { p { color: red } }
    @supports (color: red) { p { color: red } }
    @layer x { p { color: red } }
    @container n (width > 10px) { p { color: red } }
    @keyframes k { from { color: red } 50%, 60% { color: blue } to { color: green } }
    @font-face { font-family: f; src: local(f) }
    @counter-style cs { system: cyclic; symbols: a b; suffix: " " }
    p { color: red; & b { color: blue } color: green }"#;

fn rules_show_what_they_are<E: ScriptEngine>() {
    check::<E>(
        EVERY_KIND,
        &[
            (
                "[...rules].map(rule => rule.constructor.name + ' ' + rule.type).join('\\n')",
                "CSSLayerStatementRule 0\nCSSMediaRule 4\nCSSSupportsRule 12\nCSSLayerBlockRule 0\n\
                 CSSContainerRule 0\nCSSKeyframesRule 7\nCSSFontFaceRule 5\nCSSCounterStyleRule 11\n\
                 CSSStyleRule 1",
            ),
            (
                "[...rules].slice(0, 5).map(rule => rule.cssText).join('\\n')",
                "@layer a, b.c;\n\
                 @media (min-width: 10px) {\n  p { color: red; }\n}\n\
                 @supports (color: red) {\n  p { color: red; }\n}\n\
                 @layer x {\n  p { color: red; }\n}\n\
                 @container n (width > 10px) {\n  p { color: red; }\n}",
            ),
            (
                "[...rules].slice(5).map(rule => rule.cssText).join('\\n')",
                "@keyframes k { \n  0% { color: red; }\n  50%, 60% { color: blue; }\n  100% { color: green; }\n}\n\
                 @font-face { font-family: f; src: local(\"f\"); }\n\
                 @counter-style cs { system: cyclic; symbols: a b; suffix: \" \"; }\n\
                 p {\n  color: red;\n  & b { color: blue; }\n  color: green;\n}",
            ),
            (
                "[rules[1].conditionText, rules[1].media, rules[2].conditionText, rules[3].name,
                  rules[5].name, rules[7].system, rules[7].suffix, rules[8].selectorText].join('|')",
                "(min-width: 10px)|(min-width: 10px)|(color: red)|x|k|cyclic|\" \"|p",
            ),
            (
                "var media = rules[1], seen = media.matches; media.media = 'print';
                 seen = [seen, media.matches]; media.media = 'all'; sheet.deleteRule(1);
                 seen.push(media.matches, sheet.insertRule('@media (min-width: 10px) { p { color: red } }', 1)); seen.join()",
                "true,false,false,1",
            ),
            (
                "[rules[4].containerName, rules[4].containerQuery, JSON.stringify(rules[4].conditions),
                  Object.isFrozen(rules[4].conditions), rules[4].conditions === rules[4].conditions].join('|')",
                "n|(width > 10px)|[{\"name\":\"n\",\"query\":\"(width > 10px)\"}]|true|true",
            ),
            (
                "[rules[0].nameList, Object.isFrozen(rules[0].nameList),
                  rules[0].nameList === rules[0].nameList].join('|')",
                "a,b.c|true|true",
            ),
            (
                "[...rules[8].cssRules].map(rule => rule.constructor.name + ' ' + rule.type + ' ' +
                   rule.cssText + ' ' + (rule.parentRule === rules[8])).join('|')",
                "CSSStyleRule 1 & b { color: blue; } true|CSSNestedDeclarations 0 color: green; true",
            ),
            (
                "[rules[1] instanceof CSSConditionRule, rules[1] instanceof CSSGroupingRule,
                  rules[8] instanceof CSSGroupingRule, rules[8] instanceof CSSConditionRule,
                  rules[3] instanceof CSSGroupingRule, rules[0] instanceof CSSGroupingRule,
                  rules[5] instanceof CSSGroupingRule, rules[0] instanceof CSSRule].join()",
                "true,true,true,false,true,false,false,true",
            ),
            (
                "[CSSRule.STYLE_RULE, rules[0].MARGIN_RULE, CSSRule.prototype.FONT_FEATURE_VALUES_RULE,
                  'CONTAINER_RULE' in CSSRule].join()",
                "1,9,14,false",
            ),
            (
                "var before = rules[1].cssText; rules[1].cssText = 'q {}'; rules[1].cssText === before",
                "true",
            ),
        ],
    );
}

fn lists_have_an_entry_for_each_place<E: ScriptEngine>() {
    check::<E>(
        "a {} b {} @keyframes k { from {} to {} }",
        &[
            (
                "[document.styleSheets === document.styleSheets, document.styleSheets.length,
                  document.styleSheets.item(0) === sheet, document.styleSheets.item(1),
                  document.styleSheets[1]].join('|')",
                "true|1|true||",
            ),
            (
                "[sheet.cssRules === rules, sheet.rules === rules, rules[1] === rules.item(1),
                  rules[1] === [...rules][1], rules.item(3), rules[3]].join('|')",
                "true|true|true|true||",
            ),
            (
                "[Reflect.ownKeys(sheet), Reflect.ownKeys(rules), Reflect.ownKeys(document.styleSheets),
                  Reflect.ownKeys(rules[0]), Reflect.ownKeys(rules[2])].map(keys => keys.join()).join('|')",
                "|0,1,2|0||0,1",
            ),
            (
                "[1 in rules, 9 in rules, 'item' in rules, delete rules[0], delete rules[9]].join()",
                "true,false,true,false,true",
            ),
            ("rules[0] = 5; typeof rules[0]", "object"),
            (
                "attempt(function () { 'use strict'; rules[0] = 5; })",
                "TypeError",
            ),
            ("rules.extra = 5; rules.extra", "5"),
            (
                "var d = Object.getOwnPropertyDescriptor(rules, 0);
                 [d.value === rules[0], d.enumerable, d.configurable, d.writable].join()",
                "true,true,true,false",
            ),
            ("attempt(() => rules.item())", "TypeError"),
            (
                "[rules[2].length, rules[2][1].keyText, rules[2][1] === rules[2].cssRules[1],
                  [...rules[2]].length].join('|')",
                "2|100%|true|2",
            ),
            (
                "['StyleSheet', 'StyleSheetList', 'MediaList', 'CSSRuleList', 'CSSRule', 'CSSMediaRule',
                  'MediaQueryList', 'CSSStyleDeclaration'].map(function (name) {
                    var Interface = globalThis[name];
                    return attempt(() => new Interface()) + attempt(() => Interface()) + Interface.length;
                 }).every(text => text === 'TypeErrorTypeError0')",
                "true",
            ),
            (
                "attempt(() => CSSRule.prototype.cssText) + ' ' +
                 attempt(() => CSSStyleSheet.prototype.insertRule.call({}, 'p {}')) + ' ' +
                 attempt(() => Object.getOwnPropertyDescriptor(CSSRuleList.prototype, 'length').get.call(sheet))",
                "TypeError TypeError TypeError",
            ),
            (
                "var other = new Document(), none = other.styleSheets;
                 [none === other.styleSheets, none === document.styleSheets, none.length, none.item(0),
                  none instanceof StyleSheetList].join('|')",
                "true|false|0||true",
            ),
            (
                "[sheet.type, sheet.href, sheet.title, sheet.ownerNode, sheet.ownerRule,
                  sheet.parentStyleSheet, sheet.disabled].join('|')",
                "text/css||||||false",
            ),
        ],
    );
}

fn rules_are_put_in_and_taken_out<E: ScriptEngine>() {
    let sheets = Sheets::new(&["a {} b {}"]);
    let mut rt = page::<E>(&sheets);
    ask(
        &mut rt,
        &[
            ("var b = rules[1]; sheet.insertRule('c { top: 0 }')", "0"),
            (
                "rules[2] === b && b.selectorText + rules.length + rules[0].cssText",
                "b3c { top: 0px; }",
            ),
            ("sheet.insertRule('d {}', 3)", "3"),
            ("sheet.insertRule('e {}', NaN)", "0"),
            ("sheet.insertRule('f {}', 4294967297)", "1"),
            (
                "attempt(() => sheet.insertRule('g {}', -1))",
                "IndexSizeError",
            ),
            (
                "attempt(() => sheet.insertRule('g {}', 7))",
                "IndexSizeError",
            ),
            (
                "attempt(() => sheet.insertRule('g {} h {}'))",
                "SyntaxError",
            ),
            ("attempt(() => sheet.insertRule(''))", "SyntaxError"),
            ("attempt(() => sheet.insertRule())", "TypeError"),
            (
                "attempt(() => sheet.insertRule('@import \"x.css\"', 3))",
                "HierarchyRequestError",
            ),
            ("attempt(() => sheet.deleteRule())", "TypeError"),
            ("attempt(() => sheet.deleteRule(6))", "IndexSizeError"),
            (
                "sheet.deleteRule(0); sheet.deleteRule(0);
                 [...rules].map(rule => rule.selectorText).join() + (rules[2] === b)",
                "c,a,b,dtrue",
            ),
            (
                "[sheet.addRule('i', 'color: red'), sheet.addRule('j', '{ color: red }', 0), sheet.addRule()].join()",
                "-1,-1,-1",
            ),
            (
                "[rules[0], rules[5], rules[6]].map(rule => rule.cssText).join('|')",
                "j { }|i { color: red; }|undefined { }",
            ),
            ("sheet.removeRule(6); sheet.removeRule(); rules.length", "5"),
            (
                "attempt(() => sheet.replaceSync('p {}'))",
                "NotAllowedError",
            ),
        ],
    );
    assert_eq!(
        sheets.rules(0),
        [
            "c { top: 0px; }",
            "a { }",
            "b { }",
            "d { }",
            "i { color: red; }"
        ]
    );
    rt.eval("sheet.replace('p {}').then(null, error => console.log(error.name))")
        .expect("replace");
    rt.run_microtasks();
    assert_eq!(rt.host().borrow().console, ["NotAllowedError"]);
}

fn rules_inside_rules_can_be_edited<E: ScriptEngine>() {
    check::<E>(
        "@media print { a { top: 0; & b { left: 0 } right: 0 } } @supports (top: 0) {}",
        &[
            (
                "var media = rules[0], a = media.cssRules[0], b = a.cssRules[0];
                 [b.parentRule === a, a.parentRule === media, media.parentRule,
                  b.parentStyleSheet === sheet].join('|')",
                "true|true||true",
            ),
            ("media.insertRule('u {}', 0); media.cssRules[1] === a", "true"),
            ("a.insertRule('left: 1px', 1); a.cssRules[1].constructor.name", "CSSNestedDeclarations"),
            (
                "b.selectorText = '> i'; b.selectorText + '|' + a.cssText",
                "& > i|a {\n  top: 0px;\n  & > i { left: 0px; }\n  left: 1px;\n  right: 0px;\n}",
            ),
            ("b.selectorText = '> > i'; b.selectorText", "& > i"),
            ("attempt(() => media.insertRule('@import \"x.css\"'))", "HierarchyRequestError"),
            ("attempt(() => a.insertRule('@font-face {}'))", "HierarchyRequestError"),
            ("media.deleteRule(0); media.cssRules[0] === a", "true"),
            ("attempt(() => media.deleteRule(1))", "IndexSizeError"),
            (
                "b.style.left = '3px'; b.style.setProperty('top', '1px', 'important');
                 b.style.cssText + '|' + b.cssText + '|' + (b.style === b.style) + (b.style.parentRule === b)",
                "left: 3px; top: 1px !important;|& > i { left: 3px; top: 1px !important; }|truetrue",
            ),
            (
                "a.style = 'bottom: 0'; a.cssRules[2].style = 'width: 1px'; a.cssText",
                "a {\n  bottom: 0px;\n  & > i { left: 3px; top: 1px !important; }\n  left: 1px;\n  width: 1px;\n}",
            ),
        ],
    );
}

fn removed_rules_live_on_alone<E: ScriptEngine>() {
    let sheets = Sheets::new(&["@media print { a { top: 0; & b { left: 0 } } } i {}"]);
    let mut rt = page::<E>(&sheets);
    ask(
        &mut rt,
        &[
            (
                "var media = rules[0], a = media.cssRules[0], b = a.cssRules[0];
                 media.deleteRule(0);
                 [media.cssRules.length, a.parentRule, a.parentStyleSheet, b.parentRule === a,
                  b.parentStyleSheet, a.cssRules[0] === b].join('|')",
                "0|||true||true",
            ),
            ("a.cssText", "a {\n  top: 0px;\n  & b { left: 0px; }\n}"),
            (
                "b.selectorText = '> u'; b.style.top = '1px'; a.insertRule('q {}', 1); a.style.top = '';
                 a.cssText",
                "a {\n  & > u { left: 0px; top: 1px; }\n  & q { }\n}",
            ),
            ("media.insertRule('p {}'); a.cssRules.length + media.cssText", "2@media print {\n  p { }\n}"),
            (
                "sheet.deleteRule(0); media.media.mediaText = 'screen';
                 [media.conditionText, media.cssRules[0].parentRule === media, media.parentStyleSheet,
                  rules.length].join('|')",
                "screen|true||1",
            ),
            (
                "sheet.insertRule('u {}', 0); var u = rules[0]; sheet.deleteRule(0);
                 sheet.insertRule('u {}', 0); [u === rules[0], u.selectorText].join('|')",
                "false|u",
            ),
        ],
    );
    assert_eq!(sheets.rules(0), ["u { }", "i { }"]);
}

fn imported_sheets_belong_to_their_rule<E: ScriptEngine>() {
    let sheets = Sheets::default();
    let missing = sheets.add("", &[]);
    let child = sheets.add("a {}", &[]);
    let parent = sheets.add(
        "@import 'missing.css'; @import url(child.css) layer(x.y) supports(top: 0) screen; b {}",
        &[
            ("https://a.test/missing.css", missing),
            ("https://a.test/child.css", child),
        ],
    );
    let mut rt = page::<E>(&sheets);
    ask(
        &mut rt,
        &[
            (
                "var rule = rules[1], child = rule.styleSheet;
                 [document.styleSheets.length, rules.length, rule instanceof CSSImportRule, rule.type].join('|')",
                "1|3|true|3",
            ),
            (
                "[rule.href, rule.media.mediaText, rule.layerName, rule.supportsText,
                  rules[0].layerName, rules[0].supportsText, rules[0].media.mediaText].join('|')",
                "child.css|screen|x.y|top: 0|||",
            ),
            (
                "[child.ownerRule === rule, child.parentStyleSheet === sheet, child.ownerNode, child.href,
                  child.media === rule.media, child.title, child.cssRules[0].selectorText,
                  child === rule.styleSheet, rule.parentStyleSheet === sheet].join('|')",
                "true|true||https://a.test/child.css|true||a|true|true",
            ),
            (
                "rule.media = 'print'; [child.media.mediaText, rule.cssText].join('|')",
                "print|@import url(\"child.css\") layer(x.y) supports(top: 0) print;",
            ),
            (
                "sheet.deleteRule(1);
                 [rule.parentStyleSheet, child.parentStyleSheet, child.ownerRule === rule,
                  rule.styleSheet === child, child.cssRules.length, rule.cssText].join('|')",
                "||true|true|1|@import url(\"child.css\") layer(x.y) supports(top: 0) print;",
            ),
        ],
    );
    assert_eq!(
        sheets.rules(parent),
        ["@import url(\"missing.css\");", "b { }"]
    );
}

fn media_lists_change_their_queries<E: ScriptEngine>() {
    check::<E>(
        "@media screen, PRINT and (min-width:10px) { a {} }",
        &[
            (
                "var media = rules[0].media;
                 [media.length, media.mediaText, media[1], media.item(0), media.item(2), media[2]].join('|')",
                "2|screen, print and (min-width: 10px)|print and (min-width: 10px)|screen||",
            ),
            (
                "[String(media), Reflect.ownKeys(media), [...media].length, media instanceof MediaList].join('|')",
                "screen, print and (min-width: 10px)|0,1|2|true",
            ),
            ("media.appendMedium('SCREEN'); media.appendMedium('a, b'); media.appendMedium(''); media.length", "2"),
            ("media.appendMedium('tv'); rules[0].conditionText", "screen, print and (min-width: 10px), tv"),
            ("media.deleteMedium('Screen'); media.mediaText", "print and (min-width: 10px), tv"),
            ("attempt(() => media.deleteMedium('screen'))", "NotFoundError"),
            ("attempt(() => media.item()) + attempt(() => media.appendMedium())", "TypeErrorTypeError"),
            ("media.mediaText = 'foo bar'; media.mediaText + media.length", "not all1"),
            (
                "media.mediaText = null; [media.mediaText, media.length, rules[0].cssText].join('|')",
                "|0|@media  {\n  a { }\n}",
            ),
            ("rules[0].media = 'tv'; [rules[0].media === media, media.mediaText].join()", "true,tv"),
            ("sheet.media = 'Print'; [sheet.media, sheet.media === sheet.media].join()", "print,true"),
            ("sheet.disabled = 1; sheet.disabled + ' ' + rules.length", "true 1"),
        ],
    );
}

fn keyframes_are_found_and_edited<E: ScriptEngine>() {
    check::<E>(
        "@keyframes k { from { top: 0 } 50% { top: 1px } 0% { top: 2px } }",
        &[
            (
                "var frames = rules[0];
                 [frames.findRule('from') === frames[2], frames.findRule('0%, 50%'), frames.findRule('x')].join('|')",
                "true||",
            ),
            (
                "frames.appendRule('30%, 40% { left: 0 }'); frames.appendRule('x {}'); frames.appendRule('');
                 frames.length + frames[3].cssText",
                "430%, 40% { left: 0px; }",
            ),
            (
                "var middle = frames[1]; frames.deleteRule('0%'); frames.deleteRule('9%');
                 [frames.length, frames[1] === middle, middle.parentRule === frames].join()",
                "3,true,true",
            ),
            ("middle.keyText = 'to, 5%'; middle.keyText", "100%, 5%"),
            ("attempt(() => { middle.keyText = 'half'; }) + middle.keyText", "SyntaxError100%, 5%"),
            (
                "middle.style.top = '7px'; frames.name = 'other';
                 [middle.cssText, frames.name, frames.cssText.slice(0, 18)].join('|')",
                "100%, 5% { top: 7px; }|other|@keyframes other {",
            ),
            ("attempt(() => frames.findRule()) + ('insertRule' in frames)", "TypeErrorfalse"),
            (
                "frames.deleteRule('100%, 5%');
                 [middle.parentRule, middle.parentStyleSheet, middle.keyText].join('|')",
                "||100%, 5%",
            ),
        ],
    );
}

fn counter_styles_take_only_valid_values<E: ScriptEngine>() {
    check::<E>(
        "@counter-style box { system: cyclic; symbols: a b; suffix: ' ' }",
        &[
            (
                "var style = rules[0];
                 [style.name, style.system, style.symbols, style.suffix, style.additiveSymbols, style.speakAs].join('|')",
                "box|cyclic|a b|\" \"||",
            ),
            ("style.symbols = 'x y z'; style.symbols = '3px'; style.symbols", "x y z"),
            ("style.system = 'additive'; style.system", "cyclic"),
            ("style.name = 'none'; style.name = 'DISC'; style.name = 'round'; style.name", "round"),
            (
                "style.speakAs = 'bullets'; style.additiveSymbols = '1 a'; style.cssText",
                "@counter-style round { system: cyclic; symbols: x y z; additive-symbols: 1 a; suffix: \" \"; speak-as: bullets; }",
            ),
        ],
    );
}

fn font_faces_keep_descriptors<E: ScriptEngine>() {
    check::<E>(
        "@font-face { font-family: f; src: url(a.woff); font-stretch: 50% }",
        &[
            (
                "var style = rules[0].style;
                 [style instanceof CSSFontFaceDescriptors, style instanceof CSSStyleDeclaration,
                  style === rules[0].style, style.parentRule === rules[0], style.length].join()",
                "true,true,true,true,3",
            ),
            (
                "[style.fontFamily, style['font-width'], style.src, style.getPropertyPriority('src')].join('|')",
                "f|50%|url(\"a.woff\")|",
            ),
            (
                "style.fontWeight = '700'; style.setProperty('color', 'red');
                 style.setProperty('font-style', 'italic', 'important'); style.removeProperty('font-stretch');
                 rules[0].cssText",
                "@font-face { font-family: f; src: url(\"a.woff\"); font-weight: 700; }",
            ),
        ],
    );
}

fn namespaces_change_only_alone<E: ScriptEngine>() {
    check::<E>(
        "@layer z; @namespace url(http://a.test/); @namespace svg 'http://b.test/';",
        &[
            (
                "[...rules].map(rule => rule.constructor.name + ' ' + rule.type + ' ' + rule.cssText).join('\\n')",
                "CSSLayerStatementRule 0 @layer z;\n\
                 CSSNamespaceRule 10 @namespace url(\"http://a.test/\");\n\
                 CSSNamespaceRule 10 @namespace svg url(\"http://b.test/\");",
            ),
            (
                "[rules[1].prefix, rules[1].namespaceURI, rules[2].prefix, rules[2].namespaceURI].join('|')",
                "|http://a.test/|svg|http://b.test/",
            ),
            (
                "attempt(() => sheet.insertRule('@namespace x \"y\"', 3)) + ' ' + attempt(() => sheet.deleteRule(1))",
                "InvalidStateError InvalidStateError",
            ),
            (
                "var svg = rules[2]; sheet.deleteRule(0); sheet.deleteRule(1);
                 [rules.length, svg.parentStyleSheet, svg.prefix, sheet.insertRule('@namespace x \"y\"', 1),
                  rules[1].cssText].join('|')",
                "1||svg|1|@namespace x url(\"y\");",
            ),
        ],
    );
}

fn sheets_are_held_while_scripts_use_them<E: ScriptEngine>() {
    let sheets = Sheets::new(&["a {} b {}"]);
    let mut rt = page::<E>(&sheets);
    rt.eval("(function () { var a = rules[0]; sheet.deleteRule(0); a.style.top = '1px'; })()")
        .expect("a rule that is used for a moment");
    assert!(sheets.is_held(0));
    assert!(sheets.is_held(1));
    assert_eq!(sheets.rules(1), ["a { top: 1px; }"]);
    for _ in 0..3 {
        rt.collect_garbage();
        rt.run_microtasks();
    }
    assert!(sheets.is_held(0));
    assert!(!sheets.is_held(1));
}

macro_rules! backend {
    ($module:ident, $engine:ty, $($case:ident),+ $(,)?) => {
        mod $module {
            $(
                #[test]
                fn $case() {
                    super::$case::<$engine>();
                }
            )+
        }
    };
}

macro_rules! both {
    ($($case:ident),+ $(,)?) => {
        backend!(boa, script_engine_boa::BoaEngine, $($case),+);
        #[cfg(target_pointer_width = "64")]
        backend!(nova, script_engine_nova::NovaEngine, $($case),+);
    };
}

both!(
    rules_show_what_they_are,
    lists_have_an_entry_for_each_place,
    rules_are_put_in_and_taken_out,
    rules_inside_rules_can_be_edited,
    removed_rules_live_on_alone,
    imported_sheets_belong_to_their_rule,
    media_lists_change_their_queries,
    keyframes_are_found_and_edited,
    counter_styles_take_only_valid_values,
    font_faces_keep_descriptors,
    namespaces_change_only_alone,
    sheets_are_held_while_scripts_use_them,
);
