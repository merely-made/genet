use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn settle<E: ScriptEngine>(source: &str) -> String {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime
        .eval(&format!(
            "globalThis.result = 'pending'; (async function () {{ {source} }})().then(function (value) {{ result = String(value); }}, function (error) {{ result = 'threw ' + error; }});"
        ))
        .expect("eval");
    runtime.run_microtasks();
    let value = runtime.eval("result").expect("result");
    runtime.value_to_string(&value).expect("text")
}

fn base64<E: ScriptEngine>() {
    let source = r#"
      var out = [btoa(''), btoa('a\u00ff'), atob('YQ'), atob(' Y Q = = ').length, atob('/v//').charCodeAt(1)];
      function fails(run) { try { run(); return 'passed'; } catch (error) { return error.name + ' ' + (error instanceof DOMException); } }
      out.push(fails(function () { btoa('\u0100'); }), fails(function () { atob('a'); }), fails(function () { atob('YQ==='); }), fails(function () { atob('Y*=='); }), fails(function () { btoa(); }));
      return out.join('|');
    "#;
    assert_eq!(
        settle::<E>(source),
        "|Yf8=|a|1|255|InvalidCharacterError true|InvalidCharacterError true|InvalidCharacterError true|InvalidCharacterError true|TypeError false"
    );
}

fn scalar_text<E: ScriptEngine>() {
    let source = r#"
      var blob = new Blob(['\ud800x', new Uint8Array([226, 130]), '\ud83d\ude00']);
      var response = await new Response('\udc00').arrayBuffer();
      var marked = await new Response(new Uint8Array([239, 187, 191, 239, 187, 191, 97, 255])).text();
      return [await blob.text(), blob.size, Array.from(new Uint8Array(response)), Array.from(marked, function (c) { return c.codePointAt(0).toString(16); })].join('|');
    "#;
    assert_eq!(
        settle::<E>(source),
        "\u{fffd}x\u{fffd}\u{1f600}|10|239,191,189|feff,61,fffd"
    );
}

fn long_text<E: ScriptEngine>() {
    let source = r#"
      var text = 'ab\u00e9'.repeat(100000), blob = new Blob([text]);
      var form = new FormData(); form.append('field', text);
      var parts = [await blob.text(), await new Response(text).text(), new TextDecoder().decode(new TextEncoder().encode(text)), (await new Response(form).formData()).get('field')];
      return parts.every(function (part) { return part === text; }) + ' ' + blob.size + ' ' + atob(btoa('a'.repeat(300000))).length;
    "#;
    assert_eq!(settle::<E>(source), "true 400000 300000");
}

fn form_bodies_keep_byte_order_marks<E: ScriptEngine>() {
    let source = r#"
      var entries = async function (body, type) {
        var form = await new Response(body, { headers: { 'Content-Type': type } }).formData();
        return JSON.stringify(Array.from(form));
      };
      var part = '--b\r\nContent-Disposition: form-data; name="n"\r\n\r\n\ufeffv\r\n--b--\r\n';
      var seen = [
        await entries('\ufeffname=\ufeffvalue', 'application/x-www-form-urlencoded'),
        await entries('?a=1', 'application/x-www-form-urlencoded'),
        await entries(part, 'multipart/form-data; boundary=b')
      ].join('|');
      return seen.replaceAll('\ufeff', '^');
    "#;
    assert_eq!(
        settle::<E>(source),
        r#"[["^name","^value"]]|[["?a","1"]]|[["n","^v"]]"#
    );
}

macro_rules! on_both_engines {
    ($($body:ident, $bole:ident, $vano:ident;)*) => {$(
        #[test]
        fn $bole() { $body::<script_engine_boa::BoaEngine>(); }
        #[cfg(not(target_arch = "wasm32"))]
        #[test]
        fn $vano() { $body::<script_engine_nova::NovaEngine>(); }
    )*};
}

on_both_engines! {
    base64, base64_follows_the_standard_on_bole, base64_follows_the_standard_on_vano;
    scalar_text, lone_surrogates_and_bad_bytes_are_replaced_on_bole, lone_surrogates_and_bad_bytes_are_replaced_on_vano;
    form_bodies_keep_byte_order_marks, form_bodies_keep_byte_order_marks_on_bole, form_bodies_keep_byte_order_marks_on_vano;
    long_text, long_text_converts_in_linear_time_on_bole, long_text_converts_in_linear_time_on_vano;
}
