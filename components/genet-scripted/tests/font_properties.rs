#![cfg(feature = "livery")]

use genet_document_resources::ResourceResponseSnapshot;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn console<E: ScriptEngine>(script: &str) -> Vec<String> {
    let page = format!(
        "<!DOCTYPE html><div id=outer style='font: 40px serif; font-weight: 800'>\
         <p id=target></p></div><script>\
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

fn font_stretch_is_another_name_for_font_width<E: ScriptEngine>() {
    let script = "
        style.setProperty('font-stretch', '75%');
        console.log([style.cssText, style.fontStretch, style.fontWidth, style[0]].join('|'));
        console.log([computed.fontStretch, computed.getPropertyValue('font-width')].join('|'));
        style.fontWidth = 'var(--w)';
        console.log(style.getPropertyValue('font-stretch') + '|' + style.length);
        style.cssText = 'font-width: 50%; font-stretch: expanded';
        console.log(style.cssText + '|' + style.removeProperty('font-stretch') + '|' + style.length);
        console.log([CSS.supports('font-stretch', '75%'), CSS.supports('font-stretch', '75')].join('|'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "font-width: 75%;|75%|75%|font-width",
            "75%|75%",
            "var(--w)|1",
            "font-width: expanded;|expanded|0",
            "true|false",
        ]
    );
}

fn the_font_shorthand_follows_its_longhands<E: ScriptEngine>() {
    let script = "
        style.font = '10px/1 Ahem';
        console.log(style.cssText + '|' + style.font + '|' + style.length);
        style.fontVariant = 'small-caps';
        console.log(style.font + '|' + style.fontVariantCaps);
        style.fontVariant = 'titling-caps';
        console.log('[' + style.font + ']');
        style.fontVariant = 'normal';
        style.fontKerning = 'none';
        console.log('[' + style.font + ']' + style.lineHeight);
        style.font = 'italic bolder larger serif';
        console.log([style.font, computed.font, computed.fontWeight, computed.fontSize].join('|'));
        style.fontStyle = 'inherit';
        console.log('[' + style.font + ']' + computed.font);
        style.font = 'menu icon';
        console.log(style.fontStyle);
        style.font = '';
        console.log(style.length + '|' + computed.font);
    ";
    assert_eq!(
        console::<E>(script),
        [
            "font: 10px / 1 Ahem;|10px / 1 Ahem|17",
            "small-caps 10px / 1 Ahem|small-caps",
            "[]",
            "[]1",
            "italic bolder larger serif|italic 900 48px serif|900|48px",
            "[]900 48px serif",
            "inherit",
            "0|800 40px serif",
        ]
    );
}

fn variants_and_synthesis_read_back_what_was_set<E: ScriptEngine>() {
    let script = "
        style.fontVariant = 'normal';
        style.fontVariantLigatures = 'none';
        console.log(style.fontVariant + '|' + style.cssText);
        style.fontVariantCaps = 'small-caps';
        console.log('[' + style.fontVariant + ']');
        style.fontVariant = 'super jis83 historical-forms';
        console.log(style.fontVariant + '|' + computed.fontVariant);
        style.fontVariantLigatures = 'initial';
        console.log('[' + style.fontVariant + ']' + computed.fontVariant);
        style.cssText = 'font-synthesis: small-caps style weight';
        console.log(style.cssText + '|' + style.fontSynthesisPosition);
        style.fontSynthesis = 'auto';
        console.log(computed.fontSynthesis + '|' + computed.fontSynthesisStyle);
        style.cssText = 'font-feature-settings: \"tnum\", \"hist\"; font-language-override: \"ENG \"';
        console.log(style.cssText + '|' + computed.fontFeatureSettings);
    ";
    assert_eq!(
        console::<E>(script),
        [
            "none|font-variant: none;",
            "[]",
            "historical-forms jis83 super|historical-forms jis83 super",
            "[]historical-forms jis83 super",
            "font-synthesis: weight style small-caps;|none",
            "weight style small-caps|auto",
            "font-feature-settings: \"tnum\", \"hist\"; font-language-override: \"ENG\";|\
             \"hist\", \"tnum\"",
        ]
    );
}

fn the_old_gap_names_reach_the_same_properties<E: ScriptEngine>() {
    let script = "
        style.gridGap = '10px 10px';
        console.log(style.cssText + '|' + style.gridRowGap + '|' + style.length);
        console.log(['grid-gap' in computed, computed.gridGap, computed['grid-column-gap']].join('|'));
        style.gridRowGap = 'auto';
        style.setProperty('grid-row-gap', '0');
        console.log(style.gap + '|' + computed.getPropertyValue('row-gap'));
        style.setProperty('--Case', 'kept');
        console.log(computed.getPropertyValue('--Case') + '|' + computed.getPropertyValue('--case'));
    ";
    assert_eq!(
        console::<E>(script),
        [
            "gap: 10px;|10px|2",
            "true|10px|10px",
            "0px 10px|0px",
            "kept|",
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
    font_stretch_is_another_name_for_font_width,
    the_font_shorthand_follows_its_longhands,
    variants_and_synthesis_read_back_what_was_set,
    the_old_gap_names_reach_the_same_properties,
);
