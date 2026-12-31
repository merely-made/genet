//! The console a page writes to.

use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn lines<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(source).expect(source);
    let lines = rt.host().borrow().console.clone();
    lines
}

fn read<E: ScriptEngine>(source: &str) -> String {
    let mut rt = Runtime::<E>::new().expect("runtime");
    let value = rt.eval(source).expect(source);
    rt.value_to_string(&value).expect("text")
}

fn every_method_writes_what_it_was_given<E: ScriptEngine>() {
    let told = lines::<E>(
        "console.log('plain'); console.info('two', 'words'); console.warn(1, null, undefined, 5n);\
         console.debug(Symbol('s')); console.error([1, 'a', { b: true }]); console.log();\
         console.assert(true, 'no'); console.assert(false, 'x%d', 4); console.assert();\
         console.count(); console.count('a'); console.count(); console.countReset(); console.count();\
         console.group('G'); console.log('in'); console.groupEnd(); console.log('out');",
    );
    let wanted = [
        "plain",
        "two words",
        "1 null undefined 5n",
        "Symbol(s)",
        "[1, \"a\", {b: true}]",
        "Assertion failed: x4",
        "Assertion failed",
        "default: 1",
        "a: 1",
        "default: 2",
        "default: 1",
        "G",
        "  in",
        "out",
    ];
    assert_eq!(told, wanted);
}

fn placeholders_are_filled_in<E: ScriptEngine>() {
    let told = lines::<E>(
        "console.log('%s is %d, %i or %f%c%%', 'x', '4.7px', 4.7, '4.7px', 'color: red', 'more');\
         console.log('%d %i %f', Symbol(), Symbol(), Symbol()); console.log('100%', 1);\
         console.log('%o %O', [1], { a: 'b' }); console.log('%s %s', 'one');",
    );
    let wanted = [
        "x is 4, 4 or 4.7% more",
        "NaN NaN NaN",
        "100% 1",
        "[1] {a: \"b\"}",
        "one %s",
    ];
    assert_eq!(told, wanted);
}

fn odd_values_do_not_stop_the_page<E: ScriptEngine>() {
    let told = lines::<E>(
        "var ring = { get trap() { throw 1; } }; ring.self = ring; console.log(ring);\
         console.log(new Proxy({}, { ownKeys: function() { throw 1; } }));\
         console.log(Object.create(null)); console.log(new Map([[1, new Set(['a'])]]));\
         console.log(new Uint8Array(3)); console.log(function named() {}, class Kind {});\
         console.log({ a: { b: { c: { d: 1 } } } }); console.log(new Array(200).fill(0));\
         console.table([{ a: 1 }, { a: 2, b: 3 }]);",
    );
    assert_eq!(told[0], "{trap: [Getter], self: [Circular]}");
    assert_eq!(told[1..3], ["[object]", "{}"]);
    assert_eq!(told[3], "Map(1) {1 => Set(1) {\"a\"}}");
    assert_eq!(told[4], "Uint8Array(3) [0, 0, 0]");
    assert_eq!(told[5], "function named class Kind");
    assert_eq!(told[6], "{a: {b: {c: {…}}}}");
    assert!(told[7].ends_with("0, … 100 more]"), "{}", told[7]);
    assert_eq!(told[8], "(index) | a | b\n0       | 1 |\n1       | 2 | 3");
}

fn the_object_has_the_shape_the_standard_gives_it<E: ScriptEngine>() {
    let shape = "(function() {\
         var found = Object.getOwnPropertyDescriptor(globalThis, 'console');\
         var one = Object.getPrototypeOf(console), log = Object.getOwnPropertyDescriptor(console, 'log');\
         return [found.writable, found.enumerable, found.configurable, String(console),\
           Object.getOwnPropertyNames(one).length, Object.getPrototypeOf(one) === Object.prototype,\
           log.enumerable, log.writable, console.log.name, console.log.length,\
           typeof __consoleLine, Object.keys(console).length].join(); })()";
    assert_eq!(
        read::<E>(shape),
        "true,false,true,[object console],0,true,true,true,log,0,undefined,19"
    );
    let labels = "['count', 'countReset', 'time', 'timeLog', 'timeEnd'].map(function(name) {\
         try { console[name]({ toString: function() { throw new RangeError(); } }); return 'fine'; }\
         catch (error) { return error.name; } }).join()";
    assert_eq!(read::<E>(labels), ["RangeError"; 5].join(","));
}

fn only_the_newest_lines_are_kept<E: ScriptEngine>() {
    let told = lines::<E>("for (var i = 0; i < 25000; i++) console.log(i);");
    assert!(told.len() <= 10_000);
    assert_eq!(told.last().map(String::as_str), Some("24999"));
}

macro_rules! both_engines {
    ($($name:ident => $boa:ident, $nova:ident;)*) => {$(
        #[test]
        fn $boa() {
            $name::<script_engine_boa::BoaEngine>();
        }

        #[cfg(target_pointer_width = "64")]
        #[test]
        fn $nova() {
            $name::<script_engine_nova::NovaEngine>();
        }
    )*};
}

both_engines! {
    every_method_writes_what_it_was_given => every_method_boa, every_method_nova;
    placeholders_are_filled_in => placeholders_boa, placeholders_nova;
    odd_values_do_not_stop_the_page => odd_values_boa, odd_values_nova;
    the_object_has_the_shape_the_standard_gives_it => shape_boa, shape_nova;
    only_the_newest_lines_are_kept => newest_lines_boa, newest_lines_nova;
}
