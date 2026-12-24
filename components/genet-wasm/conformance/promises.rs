use super::{Harness, has_pauses};

const WAITS: &str = r#"(module
  (import "m" "wait" (func $wait (param i32) (result i32)))
  (import "m" "log" (func $log (param i32)))
  (memory (export "memory") 1)
  (global $sum (export "sum") (mut i32) (i32.const 0))
  (func (export "add") (param $n i32) (result i32)
    (loop $again
      (global.set $sum (i32.add (global.get $sum) (call $wait (local.get $n))))
      (call $log (local.get $n))
      (br_if $again (local.tee $n (i32.sub (local.get $n) (i32.const 1)))))
    global.get $sum)
  (func (export "nothing"))
  (func (export "tail") (param i32) (result i32) local.get 0 return_call $wait))"#;

const SETUP: &str = "
  const { Module, Instance, Suspending, promising } = WebAssembly;
  const caught = (f) => { try { return f(); } catch (e) { return e.name; } };
  const note = (name) => (v) => { globalThis[name] = `${v && v.name ? v.name : v}`; };
  const make = (wait, log = () => {}) =>
    new Instance(new Module(bytes), { m: { wait, log } }).exports;";

fn engine<H: Harness>() -> Option<H> {
    let mut engine = H::with_module(WAITS);
    if has_pauses() {
        return Some(engine);
    }
    let out =
        engine.run("return [typeof WebAssembly.promising, typeof WebAssembly.Suspending].join();");
    assert_eq!(out, "undefined,undefined");
    None
}

fn check<H: Harness>(body: &str, then: &str, expected: &str) {
    let Some(mut engine) = engine::<H>() else {
        return;
    };
    engine.eval(&format!("(() => {{ {SETUP}\n{body} }})();"));
    engine.pump();
    assert_eq!(engine.run(&format!("return {then};")), expected);
}

pub fn a_call_waits_for_a_promise_and_carries_on<H: Harness>() {
    check::<H>(
        "globalThis.steps = [];
         const e = make(new Suspending((n) => Promise.resolve(n * 10)), (n) => steps.push(n));
         const made = promising(e.add)(3);
         steps.push('returned', made instanceof Promise, e.sum.value);
         made.then((v) => steps.push(v));",
        "steps.join('|')",
        "returned|true|0|3|2|1|60",
    );
}

pub fn calls_that_wait_finish_in_any_order<H: Harness>() {
    check::<H>(
        "globalThis.steps = [];
         const settle = {};
         const wait = (n) => new Promise((resolve) => { settle[n] = resolve; });
         const [a, b] = [make(new Suspending(wait)), make(new Suspending(wait))];
         promising(a.add)(1).then((v) => steps.push('a', v));
         promising(b.tail)(2).then((v) => { steps.push('b', v); a.memory.grow(1); settle[1](5); });
         steps.push(a.memory.buffer.byteLength);
         settle[2](7);",
        "steps.join('|')",
        "65536|b|7|a|5",
    );
}

pub fn a_rejection_comes_out_of_the_promise<H: Harness>() {
    check::<H>(
        "const lost = new Error('lost');
         const run = (wait, arg) => promising(make(new Suspending(wait)).add)(arg);
         run(() => Promise.reject(lost), 1).then(note('a'), (e) => note('a')(e === lost));
         run(() => { throw lost; }, 1).then(note('b'), (e) => note('b')(e === lost));
         run(() => Promise.resolve(1n), 1).then(note('c'), note('c'));
         run(() => 4, 1n).then(note('d'), note('d'));
         run(() => 4, 1).then(note('e'), note('e'));",
        "[a, b, c, d, e].join('|')",
        "true|true|TypeError|TypeError|4",
    );
}

pub fn only_a_promising_call_can_wait<H: Harness>() {
    check::<H>(
        "let calls = 0;
         const wait = new Suspending(() => { calls++; return Promise.resolve(8); });
         const inner = make(wait);
         const between = make((n) => inner.add(n));
         const nested = make(new Suspending((n) => promising(inner.add)(n)));
         globalThis.direct = [caught(() => inner.add(1)), caught(() => between.add(1)), calls].join('|');
         promising(between.add)(1).then(note('a'), note('a'));
         promising(nested.add)(1).then(note('b'), note('b'));",
        "[direct, a, b].join('|')",
        "SuspendError|SuspendError|0|SuspendError|8",
    );
}

pub fn promising_and_suspending_check_their_arguments<H: Harness>() {
    check::<H>(
        "const { SuspendError } = WebAssembly;
         const e = make(() => 3);
         const f = promising(e.nothing);
         globalThis.out = [() => promising({}), () => promising(() => {}), () => new Suspending({}),
           () => Suspending(() => {}), () => make(new Suspending(() => {}).constructor.prototype)].map(caught);
         out.push(f.length, `<${f.name}>`, promising.length, Suspending.length, Suspending.name,
           `${new Suspending(() => {})}`, new SuspendError('x') instanceof Error, SuspendError.name);
         f(1, 2).then(note('a'), note('a'));
         promising(e.add)(1).then(note('b'), note('b'));",
        "[...out, a, b].join('|')",
        "TypeError|TypeError|TypeError|TypeError|LinkError|1|<>|1|1|Suspending|\
         [object WebAssembly.Suspending]|true|SuspendError|undefined|3",
    );
}

pub fn a_call_that_can_never_go_on_is_let_go<H: Harness>() {
    let Some(mut engine) = engine::<H>() else {
        return;
    };
    engine.eval(&format!(
        "(() => {{ {SETUP}
           const e = make(new Suspending(() => new Promise(() => {{}})));
           for (let i = 0; i < 4; i++) promising(e.add)(1);
         }})();"
    ));
    engine.pump();
    let before = engine.stats();
    assert!(before.handles >= 4, "{before:?}");
    for _ in 0..4 {
        engine.collect();
        engine.pump();
    }
    let after = engine.stats();
    assert_eq!((after.wrappers, after.handles), (0, 0), "{after:?}");
}
