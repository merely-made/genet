use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn console<E: ScriptEngine>(first: &str, source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><head></head><body></body></html>",
    ));
    rt.eval(
        r#"
        var body = document.body;
        function made(name, inside) {
          return (inside || body).appendChild(document.createElement(name));
        }
        function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
        "#,
    )
    .expect("helpers");
    rt.eval(first).expect("first");
    rt.eval(source).expect("script");
    rt.run_microtasks();
    let out = rt.host().borrow().console.clone();
    out
}

const THE_LONG_WAY: &str = "var kept = document.createRange();";

fn both_ways<E: ScriptEngine>(source: &str) -> Vec<String> {
    let quick = console::<E>("", source);
    assert_eq!(quick, console::<E>(THE_LONG_WAY, source));
    quick
}

fn every_context_reads_markup_the_same_way<E: ScriptEngine>() {
    let lines = both_ways::<E>(
        r#"
        var sources = ['', 'a', '<b>x</b><i class=a>y</i>', '<tr><td>1<td>2', '<option selected>a<option>b',
          '<li>1<li>2<ul><li>3</ul>', '<p>a<p>b', '<template><b>t</b></template>', '&amp;&lt;\u00e9\ud800',
          '<svg><g/><foreignObject><p>q</p></foreignObject></svg>', '<script>said = 1</scr' + 'ipt>',
          '<input type=radio name=r checked><input type=radio name=r checked>', '<!--c--><?p i?>',
          '<form id=f><input name=n value=v></form>', '\r\n<pre>\n\nx</pre>', '<body><html lang=x>', '\0<b>\0'];
        var said = 0, drawn = [];
        ['div', 'table', 'tbody', 'tr', 'select', 'textarea', 'title', 'pre', 'p', 'style', 'noscript', 'option']
          .forEach(function(name) {
            [made(name), document.createElement(name)].forEach(function(host) {
              sources.forEach(function(source) {
                host.innerHTML = source;
                drawn.push(name + ':' + host.childNodes.length + ':' + host.innerHTML + ':' + host.textContent);
              });
            });
          });
        var drawing = made('div');
        drawing.innerHTML = '<svg><g></g></svg>';
        drawing.firstChild.firstChild.innerHTML = '<circle r=1 /><Path/>';
        drawn.push(drawing.innerHTML, drawing.querySelector('circle').namespaceURI);
        console.log(drawn.join('\n'));
        console.log('scripts ' + said);
        "#,
    );
    assert!(lines[0].contains("div:2:<b>x</b><i class=\"a\">y</i>:xy"));
    assert!(lines[0].contains("tbody:1:<tr><td>1</td><td>2</td></tr>:12"));
    assert_eq!(lines[1], "scripts 0");
}

fn null_clears_and_other_values_become_text<E: ScriptEngine>() {
    let lines = both_ways::<E>(
        r#"
        var said = [];
        ['innerHTML', 'textContent'].forEach(function(field) {
          [null, undefined, 42, '', { toString: function() { return 'told'; } }].forEach(function(value) {
            var host = made('p');
            host.innerHTML = '<b>old</b>';
            host[field] = value;
            said.push(host.innerHTML + '/' + host.childNodes.length);
          });
          said.push(refused(function() { made('p')[field] = Symbol('s'); }));
        });
        var box = document.createElement('template');
        box.innerHTML = null;
        said.push(box.content.childNodes.length);
        var root = made('div').attachShadow({ mode: 'open' });
        root.innerHTML = null;
        said.push(root.childNodes.length);
        console.log(said.join());
        "#,
    );
    assert_eq!(
        lines,
        ["/0,undefined/1,42/1,/0,told/1,TypeError,/0,/0,42/1,/0,told/1,TypeError,0,0"]
    );
}

fn everyone_who_watches_hears_of_new_contents<E: ScriptEngine>() {
    let lines = both_ways::<E>(
        r#"
        var host = made('div'), old = made('b', host), said = [];
        var watcher = new MutationObserver(function(records) {
          records.forEach(function(r) {
            said.push(r.type + ':' + (r.target === host) + ':' + r.addedNodes.length + ':' + r.removedNodes.length
              + ':' + (r.removedNodes[0] === old));
          });
          console.log(said.join());
        });
        watcher.observe(host, { childList: true, subtree: true });
        host.innerHTML = '<i>1</i><i>2</i>';
        var first = host.firstChild;
        host.textContent = 'three';
        said.push(old.parentNode === null, first.parentNode === null, first.textContent);
        said.push(first.ownerDocument === document, host.firstChild.ownerDocument === document);
        "#,
    );
    assert_eq!(
        lines,
        ["true,true,1,true,true,childList:true:2:1:true,childList:true:1:2:false"]
    );
}

fn handlers_frames_and_scripts_in_markup<E: ScriptEngine>() {
    let lines = both_ways::<E>(
        r#"
        var said = [];
        var host = made('div');
        host.innerHTML = '<b onclick="said.push(this.localName + event.type)">x</b>';
        host.firstChild.click();
        host.innerHTML = '<iframe name=inside></iframe>';
        var frame = host.firstChild;
        said.push(window.length, typeof frame.contentWindow, window[0] === frame.contentWindow);
        host.innerHTML = 'gone';
        said.push(window.length, frame.contentWindow, window[0]);
        var script = document.createElement('script');
        script.textContent = "said.push('ran')";
        body.appendChild(script);
        var late = made('script');
        late.innerHTML = "said.push('late')";
        console.log(said.join());
        "#,
    );
    assert_eq!(lines, ["bclick,1,object,true,0,,,ran,late"]);
}

fn elements_of_other_documents_keep_their_owner<E: ScriptEngine>() {
    let lines = both_ways::<E>(
        r#"
        var other = document.implementation.createHTMLDocument('o'), said = [];
        other.body.innerHTML = '<p>1</p>';
        said.push(other.body.firstChild.ownerDocument === other);
        var alone = other.createElement('div');
        alone.innerHTML = '<p>2</p>';
        said.push(alone.firstChild.ownerDocument === other);
        alone.textContent = '3';
        said.push(alone.firstChild.ownerDocument === other);
        var box = document.createElement('template');
        box.innerHTML = '<div></div>';
        var inner = box.content.firstChild;
        inner.innerHTML = '<p>4</p>';
        said.push(inner.firstChild.ownerDocument === box.content.ownerDocument, inner.firstChild.ownerDocument === document);
        var xml = new DOMParser().parseFromString('<a xmlns="urn:x"/>', 'application/xml').documentElement;
        xml.innerHTML = '<B/>';
        said.push(xml.firstChild.localName, refused(function() { xml.innerHTML = '<b>'; }));
        console.log(said.join());
        "#,
    );
    assert_eq!(lines, ["true,true,true,true,false,B,SyntaxError"]);
}

fn custom_elements_in_markup_come_to_life<E: ScriptEngine>() {
    let lines = both_ways::<E>(
        r#"
        var said = [], host = made('div');
        host.innerHTML = '<x-one></x-one>';
        customElements.define('x-one', class extends HTMLElement {
          constructor() { super(); this.made = true; }
          connectedCallback() { said.push('in' + this.made + this.isConnected); }
          disconnectedCallback() { said.push('out'); }
        });
        said.push('|');
        host.innerHTML = '<p><x-one></x-one></p>';
        host.textContent = '';
        document.createElement('p').innerHTML = '<x-one></x-one>';
        console.log(said.join());
        "#,
    );
    assert_eq!(lines, ["intruetrue,|,out,intruetrue,out"]);
}

macro_rules! on_each_engine {
    ($($name:ident)*) => {
        mod boa {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_boa::BoaEngine>();
            })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_nova::NovaEngine>();
            })*
        }
    };
}

on_each_engine! {
    every_context_reads_markup_the_same_way
    null_clears_and_other_values_become_text
    everyone_who_watches_hears_of_new_contents
    handlers_frames_and_scripts_in_markup
    elements_of_other_documents_keep_their_owner
    custom_elements_in_markup_come_to_life
}
