use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn page<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://page.test/").expect("document URL");
    rt.parse_document_interleaved("<iframe srcdoc='<p></p>'></iframe>", &NoScriptLoader);
    rt.run_event_loop(100).expect("load");
    rt.eval(
        "var e = new DOMException('the message', 'NotFoundError'), out;
         function thrown(run) {
           try { run(); } catch (error) { return error.constructor.name; }
           return 'nothing';
         }",
    )
    .expect("helpers");
    rt
}

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str, expected: &str) {
    let value = rt.eval(source).expect(source);
    let value = rt.value_to_string(&value).expect("text");
    assert_eq!(value, expected, "{source}");
}

fn an_exception_is_an_error<E: ScriptEngine>() {
    let mut rt = page::<E>();
    check(&mut rt, "Error.isError(e)", "true");
    check(
        &mut rt,
        "typeof e.stack === typeof new Error().stack",
        "true",
    );
    check(
        &mut rt,
        "e instanceof DOMException && e instanceof Error",
        "true",
    );
    check(
        &mut rt,
        "Object.getPrototypeOf(DOMException) === Function.prototype",
        "true",
    );
    check(&mut rt, "String(e)", "NotFoundError: the message");
    check(
        &mut rt,
        "Object.prototype.toString.call(e)",
        "[object DOMException]",
    );
    check(&mut rt, "Object.keys(e).length", "0");
    check(
        &mut rt,
        "class Own extends DOMException {}; e = new Own('text', 'AbortError');
         [e instanceof Own, Error.isError(e), e.name, e.message, e.code].join()",
        "true,true,AbortError,text,20",
    );
}

fn its_values_come_from_the_constructor<E: ScriptEngine>() {
    let mut rt = page::<E>();
    let shown = "[e.name, e.message, e.code].join('|')";
    check(&mut rt, shown, "NotFoundError|the message|8");
    check(
        &mut rt,
        &format!("e = new DOMException(); {shown}"),
        "Error||0",
    );
    check(
        &mut rt,
        &format!("e = new DOMException(null, undefined); {shown}"),
        "Error|null|0",
    );
    check(
        &mut rt,
        &format!("e = new DOMException('', 'constructor'); {shown}"),
        "constructor||0",
    );
    check(
        &mut rt,
        "thrown(function() { DOMException(); })",
        "TypeError",
    );
    check(
        &mut rt,
        "thrown(function() { new DOMException(Symbol()); })",
        "TypeError",
    );
    check(
        &mut rt,
        "e = new DOMException('', 'SyntaxError');
         Object.defineProperty(e, 'name', { value: 'NotFoundError' });
         e.code",
        "12",
    );
}

fn its_attributes_belong_to_the_prototype<E: ScriptEngine>() {
    let mut rt = page::<E>();
    for name in ["name", "message", "code"] {
        let attribute =
            format!("Object.getOwnPropertyDescriptor(DOMException.prototype, '{name}')");
        check(
            &mut rt,
            &format!(
                "out = {attribute};
                 [typeof out.get, typeof out.set, out.enumerable, out.configurable].join()"
            ),
            "function,undefined,true,true",
        );
        check(
            &mut rt,
            "thrown(function() { out.get.call({}); }) + thrown(function() { out.get.call(1); })",
            "TypeErrorTypeError",
        );
        check(
            &mut rt,
            &format!("out.get.call(new frames[0].DOMException('m', 'AbortError')) === e.{name}"),
            "false",
        );
    }
    for target in ["DOMException", "DOMException.prototype"] {
        check(
            &mut rt,
            &format!(
                "out = Object.getOwnPropertyDescriptor({target}, 'DATA_CLONE_ERR');
                 [out.value, out.writable, out.enumerable, out.configurable, {target}.VALIDATION_ERR].join()"
            ),
            "25,false,true,false,16",
        );
    }
    check(
        &mut rt,
        "out = Object.getOwnPropertyDescriptor(self, 'DOMException');
         [out.writable, out.enumerable, out.configurable, DOMException.length].join()",
        "true,false,true,0",
    );
}

fn copies_keep_what_an_exception_says<E: ScriptEngine>() {
    let mut rt = page::<E>();
    let shown = "[out.constructor === DOMException, out.name, out.message, out.code,
                  out.stack === e.stack, out.extra, Error.isError(out)].join()";
    let kept = "true,NotFoundError,the message,8,true,,true";
    check(
        &mut rt,
        &format!("e.extra = 1; out = structuredClone([e])[0]; {shown}"),
        kept,
    );
    rt.eval(
        "var channel = new MessageChannel();
         channel.port2.onmessage = function(event) { out = event.data.e; };
         channel.port1.postMessage({ e: e });",
    )
    .expect("post");
    rt.run_event_loop(100).expect("delivery");
    check(&mut rt, shown, kept);
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $case() { super::$case::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $case() { super::$case::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both!(
    an_exception_is_an_error,
    its_values_come_from_the_constructor,
    its_attributes_belong_to_the_prototype,
    copies_keep_what_an_exception_says,
);
