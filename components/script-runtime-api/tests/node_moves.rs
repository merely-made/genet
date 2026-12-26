use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const HELPERS: &str = r#"
    var body = document.body;
    function made(name, id) { var el = document.createElement(name); if (id) el.id = id; return el; }
    function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
    function wrapped(node) { var f = document.createDocumentFragment(); f.appendChild(node); return f; }
    function drawn(node) {
      if (node.nodeType !== 1 && node.nodeType !== 11) return '"' + node.data + '"';
      var kids = Array.prototype.map.call(node.childNodes, drawn).join('');
      var shadow = node.shadowRoot ? '#' + drawn(node.shadowRoot) : '';
      return '(' + (node.id || node.nodeName) + shadow + kids + ')';
    }
"#;

fn console<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><head></head><body></body></html>",
    ));
    rt.eval(HELPERS).expect("helpers");
    rt.eval(source).expect("script");
    rt.run_microtasks();
    let out = rt.host().borrow().console.clone();
    out
}

fn a_node_moves_like_a_fragment_that_holds_it<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        function forest(prefix) {
          var top = made('div', 'top'), all = [top];
          for (var i = 0; i < 9; i++) {
            var node = i % 4 === 3 ? document.createTextNode('t' + i)
              : i % 4 === 2 ? document.createComment('c' + i) : made('p', 'n' + i);
            all.push(node);
            top.appendChild(node);
          }
          var shadow = all[1].attachShadow({ mode: 'open' });
          shadow.appendChild(made('slot', 's'));
          all.push(shadow, shadow.firstChild);
          body.appendChild(top);
          return all;
        }
        var alone = forest(), packed = forest(), seed = 7, moved = 0, thrown = 0;
        function next(n) { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % n; }
        function above(node, inner) {
          for (; inner; inner = inner.parentNode || inner.host) if (inner === node) return true;
          return false;
        }
        function step(all, p, n, r, pack) {
          var parent = all[p], node = all[n], before = r < 0 ? null : all[r];
          if (n === 0) return 'top';
          if (r === -2) return refused(function() { parent.removeChild(node); });
          if (before && before.parentNode !== parent) before = null;
          if (before === node) before = node.nextSibling;
          return refused(function() {
            var holder = parent.nodeType === 1 || parent.nodeType === 11;
            var plain = !pack || !holder || node.nodeType === 11 || above(node, parent);
            parent.insertBefore(plain ? node : wrapped(node), before);
          });
        }
        for (var i = 0; i < 400; i++) {
          var p = next(alone.length), n = next(alone.length), r = next(alone.length + 4) - 4;
          if (r === -4 || r === -3) r = -1;
          var one = step(alone, p, n, r, false), two = step(packed, p, n, r, true);
          if (one !== two) console.log(i + ' ' + one + ' ' + two);
          if (one === 'done') moved++; else thrown++;
          var shownAlone = alone.map(function(x) { return alone.indexOf(x.parentNode); }).join();
          var shownPacked = packed.map(function(x) { return packed.indexOf(x.parentNode); }).join();
          if (shownAlone !== shownPacked) { console.log(i + ' ' + shownAlone + ' ' + shownPacked); break; }
          if (drawn(alone[0]) !== drawn(packed[0])) { console.log(i + ' ' + drawn(alone[0]) + ' ' + drawn(packed[0])); break; }
        }
        console.log((moved > 100) + ' ' + (thrown > 20));
        "#,
    );
    assert_eq!(lines, ["true true"]);
}

fn moves_that_the_standard_refuses_throw<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        var a = made('div'), b = made('div'), text = document.createTextNode('x');
        a.appendChild(b); body.appendChild(a);
        var template = made('template');
        console.log(refused(function() { b.appendChild(a); }));
        console.log(refused(function() { a.appendChild(a); }));
        console.log(refused(function() { text.appendChild(b); }));
        console.log(refused(function() { a.insertBefore(text, body); }));
        console.log(refused(function() { a.removeChild(text); }));
        console.log(refused(function() { a.appendChild('text'); }));
        console.log(refused(function() { a.appendChild(document); }));
        console.log(refused(function() { a.appendChild(b.attachShadow({ mode: 'open' })); }));
        console.log(refused(function() { b.shadowRoot.appendChild(a); }));
        console.log(refused(function() { template.content.appendChild(template); }));
        console.log(refused(function() { document.appendChild(made('div')); }));
        console.log(drawn(a));
        "#,
    );
    assert_eq!(
        lines,
        [
            "HierarchyRequestError",
            "HierarchyRequestError",
            "HierarchyRequestError",
            "NotFoundError",
            "NotFoundError",
            "TypeError",
            "HierarchyRequestError",
            "HierarchyRequestError",
            "HierarchyRequestError",
            "HierarchyRequestError",
            "HierarchyRequestError",
            "(DIV(DIV#(#document-fragment)))",
        ]
    );
}

fn everyone_who_watches_hears_of_a_move<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        var host = made('div', 'host'), kid = made('p', 'kid'), told = [];
        body.appendChild(host);
        customElements.define('x-told', class extends HTMLElement {
          connectedCallback() { told.push('in'); }
          disconnectedCallback() { told.push('out'); }
        });
        new MutationObserver(function(records) {
          console.log(records.map(function(r) {
            return r.target.id + '+' + r.addedNodes.length + '-' + r.removedNodes.length
              + (r.previousSibling ? '<' + r.previousSibling.id : '') + (r.nextSibling ? '>' + r.nextSibling.id : '');
          }).join(' '));
        }).observe(host, { childList: true, subtree: true });
        var first = host.appendChild(kid) === kid;
        host.insertBefore(made('p', 'before'), kid);
        host.insertBefore(kid, host.firstChild);
        host.removeChild(kid);
        var custom = document.createElement('x-told');
        host.appendChild(custom); host.insertBefore(custom, null); host.removeChild(custom);
        console.log(first + ' ' + told.join());
        "#,
    );
    assert_eq!(
        lines,
        [
            "true in,out,in,out",
            "host+1-0 host+1-0>kid host+0-1<before host+1-0>before host+0-1>before \
             host+1-0<before host+0-1<before host+1-0<before host+0-1<before",
        ]
    );
}

fn a_node_put_before_itself_stays<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        var host = made('div', 'host'), other = made('div', 'other');
        body.appendChild(host); body.appendChild(other);
        for (var i = 0; i < 3; i++) host.appendChild(made('p', 'k' + i));
        var seen = [host.insertBefore(host.firstChild, host.firstChild).id, drawn(host)];
        host.insertBefore(host.childNodes[1], host.childNodes[1]);
        host.insertBefore(host.lastChild, host.lastChild);
        seen.push(drawn(host), refused(function() { other.insertBefore(host.firstChild, host.firstChild); }));
        var range = document.createRange();
        host.insertBefore(host.firstChild, host.firstChild);
        seen.push(drawn(host), drawn(other));
        console.log(seen.join(' '));
        "#,
    );
    let kept = "(host(k0)(k1)(k2))";
    assert_eq!(
        lines,
        [format!("k0 {kept} {kept} NotFoundError {kept} (other)")]
    );
}

fn scripts_run_once_when_they_join_the_page<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        var ran = 0, box = made('div'), script = made('script');
        script.appendChild(document.createTextNode('ran++'));
        box.appendChild(script);
        var before = ran;
        body.appendChild(box);
        body.appendChild(box);
        var empty = made('script');
        body.appendChild(empty);
        empty.appendChild(document.createTextNode('ran += 10'));
        console.log(before + ' ' + ran);
        "#,
    );
    assert_eq!(lines, ["0 11"]);
}

fn ranges_follow_moves<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        var host = made('div', 'host'), kids = [];
        body.appendChild(host);
        for (var i = 0; i < 4; i++) host.appendChild(kids[i] = made('p', 'k' + i));
        var range = document.createRange();
        range.setStart(host, 1); range.setEnd(host, 3);
        function at() { return range.startOffset + '-' + range.endOffset; }
        host.insertBefore(made('p', 'new'), kids[0]); var seen = [at()];
        host.removeChild(kids[1]); seen.push(at());
        host.appendChild(kids[0]); seen.push(at());
        range.setStart(kids[2], 0); host.removeChild(kids[2]); seen.push(range.startContainer.id + at());
        console.log(seen.join(' '));
        "#,
    );
    assert_eq!(lines, ["2-4 2-3 1-2 host1-1"]);
}

fn a_shadow_tree_is_connected_through_its_host<E: ScriptEngine>() {
    let lines = console::<E>(
        r#"
        var host = made('div'), root = host.attachShadow({ mode: 'open' }), inner = made('b');
        root.appendChild(inner);
        var template = made('template');
        body.appendChild(template);
        template.content.appendChild(made('i'));
        var seen = [inner.isConnected, root.isConnected];
        body.appendChild(host);
        seen.push(inner.isConnected, root.isConnected, template.content.firstChild.isConnected);
        seen.push(inner.getRootNode() === root, inner.getRootNode({ composed: true }) === document);
        body.removeChild(host);
        seen.push(inner.isConnected, document.isConnected);
        console.log(seen.join());
        "#,
    );
    assert_eq!(lines, ["false,false,true,true,false,true,true,false,true"]);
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
    a_node_moves_like_a_fragment_that_holds_it
    moves_that_the_standard_refuses_throw
    everyone_who_watches_hears_of_a_move
    a_node_put_before_itself_stays
    scripts_run_once_when_they_join_the_page
    ranges_follow_moves
    a_shadow_tree_is_connected_through_its_host
}
