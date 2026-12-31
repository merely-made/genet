//! Lists of words in attributes: `classList`, `relList` and their like.

use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const SETUP: &str = "
    var a = document.createElement('a');
    function trial(run) { try { return String(run()); } catch (error) { return error.name; } }
    function after(before, run) {
      if (before === null) a.removeAttribute('class');
      else a.setAttribute('class', before);
      var answer = trial(function() { return run(a.classList); });
      return answer + '|' + a.getAttribute('class');
    }";

fn check<E: ScriptEngine>(cases: &[(&str, &str)]) {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(SETUP).expect("setup");
    for (source, wanted) in cases {
        let value = rt.eval(source).expect(source);
        assert_eq!(
            rt.value_to_string(&value).expect("text"),
            *wanted,
            "{source}"
        );
    }
}

fn words_are_an_ordered_set<E: ScriptEngine>() {
    check::<E>(&[
        (
            "after(' b  a b\\tc ', l => [...l].join())",
            "b,a,c| b  a b\tc ",
        ),
        ("after(' b  a b ', l => l.add('a'))", "undefined|b a"),
        ("after('a', l => l.add('b', 'c', 'b'))", "undefined|a b c"),
        ("after(null, l => l.add())", "undefined|null"),
        ("after(null, l => l.remove('x'))", "undefined|null"),
        ("after('', l => l.remove('x'))", "undefined|"),
        ("after('a b a', l => l.remove('a'))", "undefined|b"),
        ("after('a', l => l.remove('a'))", "undefined|"),
        ("after('a b', l => l.toggle('a'))", "false|b"),
        ("after('a b', l => l.toggle('c'))", "true|a b c"),
        ("after(' a  b', l => l.toggle('a', true))", "true| a  b"),
        ("after(' a  b', l => l.toggle('c', false))", "false| a  b"),
        ("after('a  b', l => l.toggle('c', undefined))", "true|a b c"),
        ("after('a b c', l => l.replace('b', 'c'))", "true|a c"),
        ("after('c b a', l => l.replace('a', 'c'))", "true|c b"),
        ("after('a  a b', l => l.replace('a', 'a'))", "true|a b"),
        ("after('a  b', l => l.replace('x', 'c'))", "false|a  b"),
    ]);
}

fn wrong_words_are_refused_before_anything_changes<E: ScriptEngine>() {
    check::<E>(&[
        ("after('a', l => l.add('b', ''))", "SyntaxError|a"),
        ("after('a', l => l.add('b c', ''))", "SyntaxError|a"),
        (
            "after('a', l => l.add('b', 'c d'))",
            "InvalidCharacterError|a",
        ),
        (
            "after('a', l => l.toggle('\\f'))",
            "InvalidCharacterError|a",
        ),
        ("after('a', l => l.replace(' ', ''))", "SyntaxError|a"),
        ("after('a', l => l.contains(''))", "false|a"),
        ("after('a', l => l.toggle())", "TypeError|a"),
        ("after('a', l => l.replace('a'))", "TypeError|a"),
        ("after('a', l => l.item())", "TypeError|a"),
        ("after('a', l => l.supports('a'))", "TypeError|a"),
        ("trial(() => a.relList.supports('NoOpener'))", "true"),
        ("trial(() => a.relList.supports('author'))", "false"),
        ("trial(() => DOMTokenList.prototype.value)", "TypeError"),
        ("trial(() => new DOMTokenList())", "TypeError"),
    ]);
}

fn a_list_is_one_object_that_follows_its_attribute<E: ScriptEngine>() {
    check::<E>(&[
        ("a.classList === a.classList", "true"),
        ("a.classList === a.relList", "false"),
        (
            "var l = a.classList; a.className = 'x y'; [l.length, l[0], l[1], l[2], l.item(2), l.item(-1)].join()",
            "2,x,y,,,",
        ),
        ("a.className = 'q'; l.length + l[0]", "1q"),
        (
            "l.value = ' z  z '; a.className + '|' + l.length",
            " z  z |1",
        ),
        ("a.classList = 'set by name'; a.className", "set by name"),
        ("a.relList = 'opener'; a.rel", "opener"),
        (
            "l[0] = 'other'; l[7] = 'more'; [l[0], l[7], 0 in l, 7 in l].join()",
            "set,,true,false",
        ),
        (
            "trial(function() { 'use strict'; l[0] = 'no'; })",
            "TypeError",
        ),
        ("delete l[0]", "false"),
        ("delete l[9]", "true"),
        (
            "l.own = 1; Object.keys(l).join() + '|' + Object.getOwnPropertyNames(l).join()",
            "0,1,2,own|0,1,2,own",
        ),
        (
            "var d = Object.getOwnPropertyDescriptor(l, '0'); [d.value, d.writable, d.enumerable, d.configurable].join()",
            "set,false,true,true",
        ),
        (
            "l.forEach === Array.prototype.forEach && l[Symbol.iterator] === Array.prototype.values",
            "true",
        ),
        (
            "var seen = []; l.forEach((word, at, list) => seen.push(word + at + (list === l))); seen.join()",
            "set0true,by1true,name2true",
        ),
        (
            "String(l) + '|' + Object.prototype.toString.call(l)",
            "set by name|[object DOMTokenList]",
        ),
        (
            "Object.keys(DOMTokenList.prototype).join()",
            "length,value,item,contains,add,remove,toggle,replace,supports,toString,entries,forEach,keys,values",
        ),
    ]);
}

macro_rules! on_both_engines {
    ($($name:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

on_both_engines!(
    words_are_an_ordered_set,
    wrong_words_are_refused_before_anything_changes,
    a_list_is_one_object_that_follows_its_attribute,
);
