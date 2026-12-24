use super::{Harness, has_wasm3};

const THROWS: &str = r#"(module
  (import "env" "tag" (tag $t (param i32 externref)))
  (import "env" "js" (tag $js (param externref)))
  (import "env" "run" (func $run))
  (export "tag" (tag $t))
  (func (export "throw") (param i32 externref) local.get 0 local.get 1 throw $t)
  (func (export "through") call $run)
  (func (export "catch") (result i32 externref)
    (block $h (result i32 externref)
      (try_table (catch $t $h) call $run)
      i32.const -1 ref.null extern))
  (func (export "catchScript") (result externref)
    (block $h (result externref)
      (try_table (catch $js $h) call $run)
      ref.null extern))
  (func (export "rethrow")
    (block $h (result exnref)
      (try_table (catch_all_ref $h) call $run)
      return)
    throw_ref))"#;

const INSTANCE: &str = "
  const tag = new WebAssembly.Tag({ parameters: ['i32', 'externref'] });
  let run = () => {};
  const caught = (f) => { try { return f(); } catch (e) { return e; } };
  const { exports } = new WebAssembly.Instance(new WebAssembly.Module(bytes),
    { env: { tag, js: WebAssembly.JSTag, run: () => run() } });";

fn check<H: Harness>(body: &str, expected: &str) {
    let mut engine = H::with_module(THROWS);
    if !has_wasm3() {
        let out = engine.run(
            "return [WebAssembly.validate(bytes), typeof WebAssembly.Tag, typeof WebAssembly.Exception].join('|');",
        );
        assert_eq!(out, "false|undefined|undefined");
        return;
    }
    assert_eq!(engine.run(&format!("{INSTANCE}\n{body}")), expected);
}

pub fn an_exception_carries_its_payload_both_ways<H: Harness>() {
    check::<H>(
        "const object = {};
         const e = caught(() => exports.throw(7, object));
         const made = new WebAssembly.Exception(tag, [8, object]);
         run = () => { throw made; };
         const [n, ref] = exports.catch();
         return [e instanceof WebAssembly.Exception, e.is(tag), e.getArg(tag, 0),
                 e.getArg(tag, 1) === object, n, ref === object, made.getArg(tag, 0),
                 exports.tag === tag, JSON.stringify(tag.type())].join('|');",
        r#"true|true|7|true|8|true|8|true|{"parameters":["i32","externref"]}"#,
    );
}

pub fn an_exception_passing_through_wasm_is_the_same_object<H: Harness>() {
    check::<H>(
        "const made = new WebAssembly.Exception(tag, [1, null]);
         run = () => { throw made; };
         const same = [exports.through, exports.rethrow, exports.catchScript]
           .map((f) => caught(f) === made);
         run = () => exports.throw(2, null);
         const first = caught(exports.through);
         run = () => { throw first; };
         return [...same, caught(exports.rethrow) === first, first.getArg(tag, 0)].join('|');",
        "true|true|true|true|2",
    );
}

pub fn a_value_thrown_by_script_comes_out_as_itself<H: Harness>() {
    check::<H>(
        "const error = new Error('mine');
         const values = [error, 5, 2.5, 'text', null, undefined, exports.throw];
         return values.map((value) => {
           run = () => { throw value; };
           return [exports.through, exports.rethrow].every((f) => Object.is(caught(f), value))
             && Object.is(exports.catchScript(), value);
         }).join('|');",
        "true|true|true|true|true|true|true",
    );
}

pub fn wasm_errors_crossing_script_are_script_values_to_wasm<H: Harness>() {
    check::<H>(
        "run = () => { WebAssembly.Module.imports(1); };
         const type = exports.catchScript();
         run = () => new WebAssembly.Table({ element: 'anyfunc', initial: 1 }).get(3);
         const range = exports.catchScript();
         return [type instanceof TypeError, range instanceof RangeError].join('|');",
        "true|true",
    );
}

pub fn exception_methods_check_their_arguments<H: Harness>() {
    check::<H>(
        "const { Exception, Tag, JSTag } = WebAssembly;
         const made = new Exception(tag, [1, null]);
         const other = new Tag({ parameters: ['i32', 'externref'] });
         const wide = new Tag({ parameters: ['v128'] });
         const name = (f) => { const e = caught(f); return e instanceof Error ? e.name : String(e); };
         return [name(() => new Exception(JSTag, [1])), name(() => new Exception(tag, [1])),
                 name(() => new Exception(wide, [1])), name(() => new Exception(tag)),
                 name(() => made.getArg(other, 0)), name(() => made.getArg(tag, 2)),
                 name(() => made.getArg(tag, -1)), made.is(other), name(() => made.is({})),
                 name(() => Tag({ parameters: [] })), name(() => new Tag({ parameters: ['i8'] })),
                 name(() => new Exception(tag, [1n, null]))].join('|');",
        "TypeError|TypeError|TypeError|TypeError|TypeError|RangeError|TypeError|false|TypeError|TypeError|TypeError|TypeError",
    );
}

pub fn an_exception_keeps_a_stack_only_when_asked<H: Harness>() {
    check::<H>(
        "const plain = new WebAssembly.Exception(tag, [1, null]);
         const traced = new WebAssembly.Exception(tag, [1, null], { traceStack: true });
         return [plain.stack, ['string', 'undefined'].includes(typeof traced.stack),
                 plain instanceof Error, String(plain)].join('|');",
        "|true|false|[object WebAssembly.Exception]",
    );
}
