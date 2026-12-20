#![cfg(target_pointer_width = "64")]

use script_engine_api::ScriptEngine;
use script_engine_nova::NovaEngine;

fn eval(src: &str) -> String {
    let mut e = NovaEngine::new().unwrap();
    let v = e
        .eval(src)
        .unwrap_or_else(|e| panic!("eval {src:?} errored: {e}"));
    e.value_to_string(&v)
        .unwrap_or_else(|e| panic!("value_to_string errored: {e}"))
}

#[test]
fn regex_match_index_is_utf16_not_byte_offset() {
    assert_eq!(eval(r#"String("aΔo".match(/o/).index)"#), "2");
    assert_eq!(eval(r#"String("￿o".match(/o/).index)"#), "1");
    assert_eq!(eval(r#"String("abco".match(/o/).index)"#), "3");
    assert_eq!(eval(r#"String("aΔo".search(/o/))"#), "2");
    assert_eq!(eval(r#"String("Δあ\u{10437}x".match(/x/).index)"#), "4");
}

#[test]
fn regex_replace_on_non_ascii() {
    assert_eq!(eval(r#""￿foo".replace(/o/g, "x")"#), "\u{FFFF}fxx");
    assert_eq!(eval(r#""aΔo".replace(/o/, "x")"#), "a\u{394}x");
    assert_eq!(eval(r#""￿foo".replace(/f/, "F")"#), "\u{FFFF}Foo");
    assert_eq!(eval(r#""Kabc".replace(/b/, "B")"#), "\u{212A}aBc");
    assert_eq!(
        eval(r#""ΔЙあ叶葉xy".replace(/x/, "_")"#),
        "\u{394}\u{419}\u{3042}\u{53f6}\u{8449}_y"
    );
}

#[test]
fn regex_split_on_non_ascii() {
    assert_eq!(
        eval(r#"JSON.stringify("ΔЙあ叶葉".split(/,/))"#),
        "[\"\u{394}\u{419}\u{3042}\u{53f6}\u{8449}\"]"
    );
    assert_eq!(
        eval(r#"JSON.stringify("aΔbΔc".split(/Δ/))"#),
        r#"["a","b","c"]"#
    );
}

#[test]
fn regex_exec_lastindex_past_end_does_not_oob() {
    assert_eq!(
        eval(r#"String(Array.from("𠮷a𠮷b𠮷".matchAll(/(?:)/gu)).length)"#),
        "6"
    );
    assert_eq!(
        eval(r#"String(Array.from("𠮷a𠮷b𠮷".matchAll(/(?:)/gv)).length)"#),
        "6"
    );
    assert_eq!(eval(r#""𠮷".replace(/(?:)/gu, "-")"#), "-\u{20BB7}-");
    assert_eq!(
        eval(r#"Array.from("𠮷a𠮷b𠮷".matchAll(/𠮷/g)).map(m=>m.index).join(",")"#),
        "0,3,6"
    );
}

#[test]
fn substring_slice_substr_on_non_ascii() {
    assert_eq!(eval(r#""ΔЙあ叶葉".substring(1, 3)"#), "\u{419}\u{3042}");
    assert_eq!(eval(r#""ΔЙあ叶葉".slice(2)"#), "\u{3042}\u{53f6}\u{8449}");
    assert_eq!(eval(r#""ΔЙあ叶葉".substr(1, 2)"#), "\u{419}\u{3042}");
    assert_eq!(eval(r#""￿foo".substring(1)"#), "foo");
}

#[test]
fn surrogate_splitting_substring_yields_lone_surrogates() {
    assert_eq!(
        eval(
            r#"(function(){var r="\u{1F320} test \u{1F320} TEST".substring(1,9);
                 return r.length+":"+r.charCodeAt(0).toString(16)+".."+r.charCodeAt(r.length-1).toString(16);})()"#
        ),
        "8:df20..d83c"
    );
    assert_eq!(
        eval(
            r#"(function(){var r="\u{1F320}X".slice(1);return r.length+":"+r.charCodeAt(0).toString(16);})()"#
        ),
        "2:df20"
    );
    assert_eq!(
        eval(r#""\u{1F320}X".substring(0,1).charCodeAt(0).toString(16)"#),
        "d83c"
    );
}

#[test]
fn char_code_at_and_code_point_at_on_leading_astral() {
    assert_eq!(eval(r#"String("\u{1F320}X".charCodeAt(0))"#), "55356");
    assert_eq!(eval(r#"String("\u{1F320}X".charCodeAt(1))"#), "57120");
    assert_eq!(eval(r#"String("\u{1F320}X".codePointAt(1))"#), "57120");
    assert_eq!(eval(r#"String("\u{1F320}X".codePointAt(0))"#), "127776");
}

#[test]
fn search_methods_with_position_args_on_non_ascii() {
    assert_eq!(eval(r#"String("\u{1F320}x".indexOf("x", 1))"#), "2");
    assert_eq!(eval(r#"String("a\u{1F320}b".indexOf("b", 2))"#), "3");
    assert_eq!(eval(r#"String("\u{1F320}x".indexOf("x", 99))"#), "-1");
    assert_eq!(eval(r#""\u{1F320}x".includes("x", 1)"#), "true");
    assert_eq!(eval(r#""café".includes("é", 3)"#), "true");
    assert_eq!(eval(r#""café".includes("é", 4)"#), "false");
    assert_eq!(eval(r#"String("\u{1F320}x".lastIndexOf("x", 1))"#), "-1");
    assert_eq!(eval(r#"String("a\u{1F320}a".lastIndexOf("a", 2))"#), "0");
    assert_eq!(eval(r#"String("ΔΔ".lastIndexOf("x", 1))"#), "-1");
    assert_eq!(eval(r#""café".startsWith("é", 3)"#), "true");
    assert_eq!(eval(r#""café".endsWith("f", 3)"#), "true");
    assert_eq!(eval(r#""\u{1F320}x".endsWith("\u{1F320}", 2)"#), "true");
}
