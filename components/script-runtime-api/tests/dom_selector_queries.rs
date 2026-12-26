use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn runtime<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><body><div id='a:b' class='hit' data-note='x,y'></div><p class='hit'></p><p></p></body></html>",
    ));
    rt
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, expression: &str) -> String {
    let value = rt.eval(expression).expect("selector expression");
    rt.value_to_string(&value).expect("selector result")
}

fn grammar_scope_and_errors<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    assert_eq!(
        read(&mut rt, r#"document.querySelectorAll('div + p, p ~ p').length"#),
        "2"
    );
    assert_eq!(
        read(&mut rt, r#"document.querySelector('#a\\:b').id"#),
        "a:b"
    );
    assert_eq!(
        read(&mut rt, r#"document.querySelectorAll('[data-note="x,y"], p').length"#),
        "3"
    );
    assert_eq!(
        read(&mut rt, r#"document.querySelector('DIV').id"#),
        "a:b"
    );
    assert_eq!(
        read(&mut rt, r#"document.querySelectorAll('svg linearGradient').length"#),
        "0"
    );
    assert_eq!(
        read(&mut rt, r#"var root = document.createElement('section'); root.innerHTML = '<p class="hit"></p>'; document.body.appendChild(root); root.querySelectorAll(':scope > p').length + ',' + root.querySelectorAll(':root > p').length + ',' + root.matches(':scope') + ',' + document.querySelector(':scope').tagName"#),
        "1,0,true,HTML"
    );
    assert_eq!(
        read(&mut rt, r#"function errorName(f) { try { f(); return 'none'; } catch (e) { return e.name; } }
            [errorName(function(){ document.querySelector('div,'); }),
             errorName(function(){ document.querySelectorAll('p, :unsupported'); }),
             errorName(function(){ root.matches('p +'); })].join(',')"#),
        "SyntaxError,SyntaxError,SyntaxError"
    );
    assert_eq!(
        read(&mut rt, r#"var required = document.createElement('input'); required.required = true;
            document.body.appendChild(required); [required.matches(':invalid'), document.querySelectorAll('input:invalid').length].join(',')"#),
        "true,1"
    );
}

fn what_an_element_is<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html lang='fr'><body><a id='link' href='/x'>x</a>\
         <fieldset id='closed' disabled><input id='inside'></fieldset>\
         <input id='box' type='checkbox' checked><input id='mixed' type='checkbox'>\
         <p id='right' dir='rtl'></p><x-card id='card'></x-card></body></html>",
    ));
    rt.eval(
        "var ids = function (selector) {
             return Array.from(document.body.querySelectorAll(selector), e => e.id).join(' ');
         };
         mixed.indeterminate = true;
         box.checked = false;",
    )
    .expect("set the page up");
    for (selector, expected) in [
        (":link", "link"),
        (":disabled", "closed inside"),
        (":checked", ""),
        (":indeterminate", "mixed"),
        (":default", "box"),
        (":dir(rtl)", "right"),
        (":not(:defined)", "card"),
        (":lang(fr):read-write", ""),
        (":target", ""),
        ("::marker, ::-webkit-meter-bar", ""),
    ] {
        assert_eq!(
            read(&mut rt, &format!("ids('{selector}')")),
            expected,
            "{selector}"
        );
    }
    assert_eq!(
        read(
            &mut rt,
            "customElements.define('x-card', class extends HTMLElement {}); ids(':not(:defined)')"
        ),
        ""
    );
}

fn case_shadow_and_snapshot<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    assert_eq!(
        read(&mut rt, r#"var xml = new DOMParser().parseFromString('<Root><Item DATA-X="A"/></Root>', 'text/xml');
            [xml.querySelectorAll('Item').length, xml.querySelectorAll('item').length,
             xml.querySelectorAll('[DATA-X]').length, xml.querySelectorAll('[data-x]').length].join(',')"#),
        "1,0,1,0"
    );
    assert_eq!(
        read(&mut rt, r#"var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
            var gradient = document.createElementNS('http://www.w3.org/2000/svg', 'linearGradient');
            svg.appendChild(gradient); document.body.appendChild(svg);
            [document.querySelectorAll('linearGradient').length, document.querySelectorAll('lineargradient').length].join(',')"#),
        "1,0"
    );
    assert_eq!(
        read(&mut rt, r#"var host = document.createElement('div'); host.innerHTML = '<span class="hit"></span>';
            document.body.appendChild(host); var shadow = host.attachShadow({mode:'open'});
            shadow.innerHTML = '<span class="hit"></span>';
            [document.querySelectorAll('.hit').length, host.querySelectorAll('.hit').length,
             shadow.querySelectorAll('.hit').length, shadow.querySelectorAll('div span').length].join(',')"#),
        "3,1,1,0"
    );
    assert_eq!(
        read(&mut rt, r#"var snapshot = document.querySelectorAll('p'); var old = snapshot[0];
            old.remove(); [snapshot.length, snapshot[0] === old, document.querySelectorAll('p').length].join(',')"#),
        "2,true,1"
    );
    assert_eq!(
        read(&mut rt, r#"var scope = document.createElement('div'); scope.innerHTML = '<i></i><i></i>';
            document.body.appendChild(scope); var first = scope.firstChild, last = scope.lastChild, seen = [];
            __querySelectorAll(scope.__ref, 'i', 'true', function(ref) {
                seen.push(ref === first.__ref ? 'first' : ref === last.__ref ? 'last' : 'other');
                if (seen.length === 1) scope.removeChild(last);
            });
            seen.join(',')"#),
        "first,last"
    );
}

#[test]
fn boa_selector_queries() {
    grammar_scope_and_errors::<script_engine_boa::BoaEngine>();
    what_an_element_is::<script_engine_boa::BoaEngine>();
    case_shadow_and_snapshot::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn nova_selector_queries() {
    grammar_scope_and_errors::<script_engine_nova::NovaEngine>();
    what_an_element_is::<script_engine_nova::NovaEngine>();
    case_shadow_and_snapshot::<script_engine_nova::NovaEngine>();
}
