//! Slots: which nodes they take, and when scripts hear about it.

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const HELPERS: &str = "\
    var host = document.getElementById('host'), log = [];\
    function names(nodes) { return nodes.map(function(n) { return n.id || n.data || n.localName; }).join(); }\
    function kind(run) { try { run(); return 'fine'; } catch (error) { return error.name; } }\
    function shadow(html, how) {\
      var root = host.attachShadow({ mode: 'open', slotAssignment: how || 'named' });\
      root.innerHTML = html;\
      root.addEventListener('slotchange', function(event) { log.push(event.target.id + ':' + event.bubbles); });\
      return root;\
    }";

fn page<E: ScriptEngine>(html: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(html));
    rt.eval(HELPERS).expect("helpers");
    rt.run_microtasks();
    rt
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt.eval(source).expect(source);
    rt.value_to_string(&value).expect("text")
}

fn one_event_follows_many_changes<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=host></div>");
    rt.eval(
        "var root = shadow('<slot id=s></slot>'); log = [];\
         new MutationObserver(function() { log.push('records'); }).observe(host, { childList: true });\
         Promise.resolve().then(function() { log.push('earlier'); });\
         for (var i = 0; i < 5; i++) host.appendChild(document.createElement('b'));\
         Promise.resolve().then(function() { log.push('later'); });\
         log.push('script');",
    )
    .expect("changes");
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "log.join()"),
        "script,earlier,records,s:true,later"
    );
    rt.eval("log = []; host.firstChild.remove(); host.firstChild.slot = 'none';")
        .expect("more");
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "log.join()"), "records,s:true");
    assert_eq!(read(&mut rt, "root.firstChild.assignedNodes().length"), "3");
}

fn a_hand_picks_elements_and_texts<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=host><i id=a></i><i id=b></i></div><i id=c></i>");
    rt.eval(
        "var root = shadow('<slot id=s></slot><slot id=t></slot>', 'manual');\
         var s = root.getElementById('s'), t = root.getElementById('t');\
         var a = document.getElementById('a'), b = document.getElementById('b');\
         var c = document.getElementById('c');",
    )
    .expect("setup");
    let refused = "[[a, b], document.createComment('x'), document, 'a', null]\
                   .map(function(given) { return kind(function() { s.assign(given); }); }).join()";
    assert_eq!(read(&mut rt, refused), ["TypeError"; 5].join(","));
    assert_eq!(
        read(&mut rt, "kind(function() { s.assign.call(a, b); })"),
        "TypeError"
    );
    assert_eq!(
        read(&mut rt, "s.assign(b, c, a, b); names(s.assignedNodes())"),
        "b,a"
    );
    assert_eq!(
        read(&mut rt, "host.append(c); names(s.assignedNodes())"),
        "b,c,a"
    );
    assert_eq!(
        read(
            &mut rt,
            "t.assign(a); names(s.assignedNodes()) + '|' + names(t.assignedNodes())"
        ),
        "b,c|a"
    );
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "log.join()"), "s:true,t:true");
    assert_eq!(
        read(&mut rt, "s.assign.length + ' ' + s.assignedNodes.length"),
        "0 0"
    );
}

fn flattened_nodes_hold_no_comments<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=host></div>");
    rt.eval(
        "var root = shadow('<slot id=s><slot id=t name=t>x<!--y--><b></b></slot></slot>');\
         var s = root.getElementById('s'), loose = document.createElement('slot');\
         loose.append('z');",
    )
    .expect("setup");
    assert_eq!(
        read(&mut rt, "names(s.assignedNodes({ flatten: true }))"),
        "x,b"
    );
    assert_eq!(
        read(&mut rt, "names(s.assignedElements({ flatten: true }))"),
        "b"
    );
    assert_eq!(read(&mut rt, "s.assignedNodes().length"), "0");
    assert_eq!(
        read(&mut rt, "loose.assignedNodes({ flatten: true }).length"),
        "0"
    );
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
    one_event_follows_many_changes => one_event_follows_many_changes_boa, one_event_follows_many_changes_nova;
    a_hand_picks_elements_and_texts => a_hand_picks_elements_and_texts_boa, a_hand_picks_elements_and_texts_nova;
    flattened_nodes_hold_no_comments => flattened_nodes_hold_no_comments_boa, flattened_nodes_hold_no_comments_nova;
}
