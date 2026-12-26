#![cfg(feature = "livery")]

use genet_document_resources::ResourceResponseSnapshot;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn console<E: ScriptEngine>(script: &str) -> Vec<String> {
    let page = format!(
        "<!DOCTYPE html><style>p {{ margin: 0; }}</style><p id=target></p><script>\
         const target = document.getElementById('target');\
         const style = target.style;\
         const computed = getComputedStyle(target);\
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

fn a_shorthand_and_its_sides_are_one<E: ScriptEngine>() {
    let script = "
        style.margin = '1px 2px';
        console.log([style.marginRight, style.margin, style.cssText, computed.margin].join('|'));
        style.marginTop = '3px';
        console.log([style.margin, target.getAttribute('style')].join('|'));
        console.log(style.removeProperty('margin-left') + '|' + style.margin + '|' + style.cssText);
        style.cssText = 'border: 1px red; border-radius: 4px 4px';
        console.log([style.border, style.borderTop, style.borderWidth, style.borderRadius].join('|'));
        style.borderLeftWidth = '2px';
        console.log('[' + style.border + ']' + style.borderWidth + '|' + style.cssText);
        style.cssText = 'padding: var(--gap)';
        console.log([style.padding, style.paddingTop, style.length, style.cssText].join('|'));
        style.paddingTop = '1px';
        console.log('[' + style.padding + ']');
        console.log([CSS.supports('margin', '1px'), CSS.supports('margin', 'red')].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "2px|1px 2px|margin: 1px 2px;|1px 2px",
            "3px 2px 1px|margin: 3px 2px 1px;",
            "2px||margin-top: 3px; margin-right: 2px; margin-bottom: 1px;",
            "1px red|1px red|1px|4px",
            "[]1px 1px 1px 2px|border-width: 1px 1px 1px 2px; border-style: none; \
             border-color: red; border-radius: 4px;",
            "var(--gap)||4|padding: var(--gap);",
            "[]",
            "true|false",
        ]
    );
}

fn sides_that_follow_the_writing_direction_keep_their_order<E: ScriptEngine>() {
    let script = "
        style.cssText = 'margin: 1px; margin-inline: 2px; margin-block: 3px';
        console.log(style.cssText);
        style.cssText = 'margin: 1px; margin-inline: 2px; margin-block: 3px; margin-inline-end: 4px; margin-bottom: 5px';
        console.log(style.cssText);
        style.cssText = 'padding-inline-start: 1px; padding-left: 2px';
        console.log(computed.paddingLeft);
        style.paddingInlineStart = '3px';
        console.log(style.cssText + computed.paddingLeft);
        style.padding = '4px';
        console.log(style.cssText + computed.paddingLeft);
        style.cssText = 'color: red; padding-left: 2px';
        style.color = 'blue';
        console.log(style.cssText);
    ";
    assert_eq!(
        console::<E>(script),
        [
            "margin: 1px; margin-inline: 2px; margin-block: 3px;",
            "margin-top: 1px; margin-right: 1px; margin-left: 1px; margin-inline-start: 2px; \
             margin-block: 3px; margin-inline-end: 4px; margin-bottom: 5px;",
            "2px",
            "padding-left: 2px; padding-inline-start: 3px;3px",
            "padding-inline-start: 3px; padding: 4px;4px",
            "color: blue; padding-left: 2px;",
        ]
    );
}

fn a_shorthand_with_a_variable_outlives_the_change_of_one_part<E: ScriptEngine>() {
    let script = "
        const show = (...names) => console.log(style.cssText + '|' + names.map(name => computed[name]).join('|'));
        style.cssText = '--one: 1px; --left: 3px dotted red; border-style: dashed; ' +
            'border-left: 5px solid; border-width: var(--one)';
        style.borderLeft = 'var(--left)';
        show('borderTopWidth', 'borderLeftWidth', 'borderLeftStyle');
        style.cssText = '--ink: red; background: var(--ink)';
        style.backgroundRepeat = 'no-repeat';
        show('backgroundColor', 'backgroundRepeat');
        style.cssText = '--one: 1px; margin: var(--one)';
        style.setProperty('margin-top', '2px', 'important');
        show('marginTop', 'marginLeft');
    ";
    assert_eq!(
        console::<E>(script),
        [
            "--one: 1px; --left: 3px dotted red; border-top-style: dashed; border-right-style: dashed; \
             border-bottom-style: dashed; border-width: var(--one); border-left: var(--left);\
             |1px|3px|dotted",
            "--ink: red; background: var(--ink); background-repeat: no-repeat;|rgb(255, 0, 0)|no-repeat",
            "--one: 1px; margin: var(--one); margin-top: 2px !important;|2px|1px",
        ]
    );
}

fn a_style_knows_which_properties_exist<E: ScriptEngine>() {
    let script = "
        console.log(['gap', 'margin-top', 'marginTop', 'cssFloat', 'float', 'wordWrap', 'margin', 'cssText', 'item']
            .every(name => name in style && name in computed));
        console.log(['Margin', 'nonsense', '--gap', 'mask', 0].some(name => name in style));
        console.log([style.nonsense, style.marginTop === '', style[0], Object.keys(style).length].join('|'));
        style.cssFloat = 'left';
        style.wordWrap = 'anywhere';
        style.nonsense = 'kept';
        console.log([style.float, style.overflowWrap, style.nonsense, style.length, style[1], style.cssText].join('|'));
        style.setProperty('nonsense', '1');
        style.setProperty('mask', 'none');
        console.log([style.mask, style.length, 2 in style, 3 in style].join('|'));
        console.log([style === target.style, style instanceof CSSStyleProperties,
            style instanceof CSSStyleDeclaration, String(style), style.parentRule].join('|'));
        console.log([...style].join('|') + '|' + Object.keys(style).join('|'));
        console.log(['webkitTransform', 'WebkitTransform', '-webkit-transform'].every(name => name in style));
        style.cssText = '-webkit-box-sizing: border-box';
        style.webkitTransform = 'none';
        console.log([style.transform, style.WebkitBoxSizing, style.cssText].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "true",
            "false",
            "|true||0",
            "left|anywhere|kept|2|overflow-wrap|float: left; overflow-wrap: anywhere;",
            "none|3|true|false",
            "true|true|true|[object CSSStyleProperties]|",
            "float|overflow-wrap|mask|0|1|2|nonsense",
            "true",
            "none|border-box|box-sizing: border-box; transform: none;",
        ]
    );
}

fn only_a_change_is_written<E: ScriptEngine>() {
    let script = "
        const seen = new MutationObserver(() => {});
        seen.observe(target, { attributes: true });
        const writes = change => { change(); return seen.takeRecords().length; };
        console.log([
            writes(() => { style.color = 'red'; }),
            writes(() => { style.color = 'red'; }),
            writes(() => { style.color = 'nonsense'; }),
            writes(() => { style.setProperty('color', 'red', 'important'); }),
            writes(() => { style.removeProperty('width'); }),
            writes(() => { style.margin = '1px'; }),
            writes(() => { style.marginTop = '1px'; }),
            writes(() => { style.cssText = style.cssText; }),
            writes(() => { style.margin = ''; }),
        ].join());
        console.log(style.getPropertyPriority('color') + '|' + style.getPropertyPriority('margin'));
        style.color = '';
        console.log('[' + target.getAttribute('style') + ']');
        style.cssText = 'margin: 1px !important; margin-top: 2px';
        console.log([style.margin, style.getPropertyPriority('margin')].join('|'));
        style.marginTop = '2px';
        console.log([style.margin, style.getPropertyPriority('margin'), style.cssText].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "1,0,0,1,0,1,0,1,1",
            "important|",
            "[]",
            "1px|important",
            "||margin-top: 2px; margin-right: 1px !important; margin-bottom: 1px !important; \
             margin-left: 1px !important;",
        ]
    );
}

fn a_computed_style_lists_every_longhand_and_refuses_changes<E: ScriptEngine>() {
    let script = "
        const names = [...computed];
        console.log([names.length > 200, names.length === computed.length, computed.item(0) === names[0],
            String(names) === String([...names].sort())].join('|'));
        console.log(['margin-top', 'margin-block-start', 'float'].every(name => names.includes(name)));
        console.log(['margin', 'margin-block', 'word-wrap', 'mask'].some(name => names.includes(name)));
        const refused = change => { try { change(); return 'changed'; } catch (error) { return error.name; } };
        console.log([
            refused(() => { computed.color = 'red'; }),
            refused(() => { computed.cssText = ''; }),
            refused(() => { computed.setProperty('color', 'red'); }),
            refused(() => { computed.removeProperty('color'); }),
        ].join('|'));
        style.cssText = 'border: 1px solid red; margin-inline: 1px 2px; inset-block: 3px; position: relative';
        console.log([computed.border, computed.borderTop, computed.borderWidth, computed.borderColor].join('|'));
        console.log([computed.margin, computed.marginInline, computed.insetBlock, computed.marginInlineEnd].join('|'));
        style.borderLeft = '2px solid red';
        console.log('[' + computed.border + ']' + computed.borderWidth);
        const gone = document.createElement('p');
        console.log([getComputedStyle(gone).length, getComputedStyle(gone).color === '', computed.cssText === ''].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "true|true|true|true",
            "true",
            "false",
            "NoModificationAllowedError|NoModificationAllowedError|\
             NoModificationAllowedError|NoModificationAllowedError",
            "1px solid rgb(255, 0, 0)|1px solid rgb(255, 0, 0)|1px|rgb(255, 0, 0)",
            "0px 2px 0px 1px|1px 2px|3px|2px",
            "[]1px 1px 1px 2px",
            "0|true|true",
        ]
    );
}

fn what_names_no_pseudo_element_has_no_style<E: ScriptEngine>() {
    let script = "
        const known = pseudo => getComputedStyle(target, pseudo).length === computed.length;
        console.log(['', null, undefined, 'before', ':before', '::after', '::marker', '::selection'].map(known).join('|'));
        console.log(['::before(x)', ':marker', ':hover', '::nothing', '::', '::highlight(1)', '::slotted(p)',
            '::-webkit-anything', '::before::after', '::after p'].map(known).join('|'));
        const none = getComputedStyle(target, '::nothing');
        console.log([none.length, none.color, none.getPropertyValue('display')].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "true|true|true|true|true|true|true|true",
            "false|false|false|false|false|false|false|false|false|false",
            "0||",
        ]
    );
}

fn a_rules_style_works_the_same_way<E: ScriptEngine>() {
    let script = "
        const rule = document.styleSheets[0].cssRules[0];
        rule.style.margin = '1px 2px';
        console.log([rule.style === rule.style, rule.style.parentRule === rule, rule.style.marginLeft].join('|'));
        console.log(rule.cssText + '|' + computed.margin);
        rule.style.marginInlineStart = '5px';
        console.log(rule.style.cssText + '|' + computed.margin);
        rule.style = 'padding: 1px';
        console.log(rule.style.length + '|' + rule.style.cssText + '|' + computed.margin);
    ";
    assert_eq!(
        console::<E>(script),
        [
            "true|true|2px",
            "p { margin: 1px 2px; }|1px 2px",
            "margin: 1px 2px; margin-inline-start: 5px;|1px 2px 1px 5px",
            "4|padding: 1px;|16px 0px",
        ]
    );
}

fn all_stands_for_every_property_but_the_direction<E: ScriptEngine>() {
    let script = "
        style.cssText = 'width: 100px; --a: a; all: inherit; --b: b; height: inherit';
        console.log([style.cssText, style.all, style.width, style.margin].join('|'));
        style.cssText = 'direction: ltr; all: inherit; unicode-bidi: plaintext';
        console.log(style.cssText);
        style.cssText = 'cursor: pointer; color: red; all: initial';
        console.log(style.cssText);
        style.color = 'red';
        console.log(['[' + style.all + ']', style.width, style.color, computed.color].join('|'));
        style.color = 'initial';
        console.log(style.cssText);
        style.setProperty('all', 'unset', 'important');
        style.setProperty('all', 'red');
        console.log(style.cssText + style.getPropertyPriority('all'));
        style.cssText = 'cursor: pointer; --a: 1; direction: rtl; all: initial; color: red';
        console.log(['[' + style.removeProperty('all') + ']', style.cssText].join('|'));
        style.cssText = 'color: red !important; all: initial; margin-top: 1px';
        console.log([style.color, style.font, style.marginTop, '[' + style.margin + ']'].join('|'));
        style.cssText = 'all: var(--all)';
        console.log([style.all, '[' + style.width + ']', style.cssText].join('|'));
        style.color = 'red';
        console.log(style.cssText);
        console.log([CSS.supports('all', 'revert-rule'), CSS.supports('all', 'red'), 'all' in style,
            '[' + computed.all + ']'].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "--a: a; all: inherit; --b: b;|inherit|inherit|inherit",
            "direction: ltr; all: inherit; unicode-bidi: plaintext;",
            "all: initial;",
            "[]|initial|red|rgb(255, 0, 0)",
            "all: initial;",
            "all: unset !important;important",
            "[]|--a: 1; direction: rtl;",
            "red|initial|1px|[]",
            "var(--all)|[]|all: var(--all);",
            "all: var(--all); color: red;",
            "true|false|true|[]",
        ]
    );
}

fn a_value_can_go_back_to_what_lies_below<E: ScriptEngine>() {
    let script = "
        const rule = document.styleSheets[0].cssRules[0];
        const margins = values => values.map(value => {
            style.margin = value;
            return computed.margin;
        }).join('|');
        console.log(margins(['3px', 'initial', 'revert-layer', 'revert-rule', 'revert',
            'var(--none, revert)', 'var(--none, revert-layer)']));
        style.setProperty('margin', 'revert-layer', 'important');
        rule.style.setProperty('margin', '5px', 'important');
        console.log(computed.margin);
        rule.style.margin = 'revert';
        console.log(rule.cssText + '|' + computed.margin);
        const all = values => values.map(value => {
            style.all = value;
            return computed.display + ' ' + computed.margin;
        }).join('|');
        rule.style.cssText = 'margin: 0; display: flex';
        console.log(all(['initial', 'revert-layer', 'revert']));
        style.cssText = '--a: revert-layer; --b: initial';
        rule.style.cssText = '--a: 1; --b: 2; --c: 3';
        console.log(['--a', '--b', '--c'].map(name => computed.getPropertyValue(name)).join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "3px|0px|0px|0px|16px 0px|16px 0px|0px",
            "5px",
            "p { margin: revert; }|16px 0px",
            "inline 0px|flex 0px|block 16px 0px",
            "1||3",
        ]
    );
}

macro_rules! on_both_engines {
    ($($test:ident),+ $(,)?) => {
        mod bole {
            $(#[test]
            fn $test() {
                super::$test::<script_engine_boa::BoaEngine>();
            })+
        }

        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod vano {
            $(#[test]
            fn $test() {
                super::$test::<script_engine_nova::NovaEngine>();
            })+
        }
    };
}

on_both_engines!(
    a_shorthand_and_its_sides_are_one,
    sides_that_follow_the_writing_direction_keep_their_order,
    a_shorthand_with_a_variable_outlives_the_change_of_one_part,
    a_style_knows_which_properties_exist,
    only_a_change_is_written,
    a_computed_style_lists_every_longhand_and_refuses_changes,
    what_names_no_pseudo_element_has_no_style,
    a_rules_style_works_the_same_way,
    all_stands_for_every_property_but_the_direction,
    a_value_can_go_back_to_what_lies_below,
);
