use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn console<E: ScriptEngine>(page: &str, source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(page));
    rt.eval(
        r#"
        function made(name, id, called) {
          var el = document.createElement(name);
          if (id) el.id = id;
          if (called) el.setAttribute('name', called);
          return document.body.appendChild(el);
        }
        function own(holder, key) { return Object.getOwnPropertyDescriptor(holder, key) !== undefined; }
        "#,
    )
    .expect("helpers");
    rt.eval(source).expect("script");
    rt.run_microtasks();
    let _ = rt.run_timers(100, 1.0e9);
    let out = rt.host().borrow().console.clone();
    out
}

const EMPTY: &str = "<!doctype html><html><head></head><body></body></html>";

fn an_element_is_known_by_its_id_while_it_is_in_the_page<E: ScriptEngine>() {
    let lines = console::<E>(
        "<!doctype html><html><body><p id=early></p></body></html>",
        r#"
        var log = [early === document.getElementById('early'), typeof late];
        var late1 = made('p', 'late');
        log.push(late === late1, window.late === late1, 'late' in window, own(window, 'late'));
        late1.id = 'later';
        log.push(typeof late, later === late1);
        var kept = late1;
        kept.remove();
        log.push(typeof later, 'later' in window);
        document.body.appendChild(kept);
        log.push(later === kept);
        console.log(log.join());
        "#,
    );
    assert_eq!(
        lines,
        ["true,undefined,true,true,true,false,undefined,true,undefined,false,true"]
    );
}

fn some_elements_are_known_by_their_name<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        var log = [];
        ['embed', 'form', 'img', 'object', 'input', 'p', 'a'].forEach(function(kind) {
          var el = made(kind, '', 'n-' + kind);
          log.push(window['n-' + kind] === el);
        });
        var svg = document.createElementNS('http://www.w3.org/2000/svg', 'g');
        svg.id = 'drawn';
        document.body.appendChild(svg);
        log.push(typeof drawn);
        console.log(log.join());
        "#,
    );
    assert_eq!(lines, ["true,true,true,true,false,false,false,undefined"]);
}

fn several_elements_make_a_live_collection<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        var second = made('p', 'x'), third = made('form', 'y', 'x'), alone = made('form', 'z', 'z');
        var first = document.body.insertBefore(document.createElement('b'), second);
        first.id = 'x';
        var found = window.x;
        var log = [found instanceof HTMLCollection, found.length];
        log.push(found[0] === first, found[1] === second, found[2] === third, z === alone);
        first.remove(); third.remove();
        log.push(found.length, x === second);
        console.log(log.join());
        "#,
    );
    assert_eq!(lines, ["true,3,true,true,true,true,1,true"]);
}

fn what_the_window_already_has_comes_first<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        var taken = 'mine';
        made('p', 'taken'); made('p', 'document'); made('p', 'toString'); made('p', 'shared');
        EventTarget.prototype.shared = 'shared';
        var names = Object.getPrototypeOf(Window.prototype);
        var log = [taken, window.document === document, typeof toString, shared, own(names, 'taken')];
        delete EventTarget.prototype.shared;
        log.push(shared === document.getElementById('shared'), own(names, 'shared'));
        var given = Object.getOwnPropertyDescriptor(names, 'shared');
        log.push(given.writable, given.enumerable, given.configurable, Object.keys(window).indexOf('shared'));
        shared = 5;
        log.push(shared, own(window, 'shared'), own(names, 'shared'), delete window.shared, typeof shared);
        log.push(Reflect.defineProperty(names, 'q', { value: 1 }), Reflect.deleteProperty(names, 'shared'));
        log.push(Reflect.preventExtensions(names), Reflect.setPrototypeOf(names, null));
        log.push(window instanceof EventTarget);
        console.log(log.join());
        "#,
    );
    assert_eq!(
        lines,
        [
            "mine,true,function,shared,true,true,true,true,false,true,-1,5,true,true,true,object,\
             false,false,false,false,true"
        ]
    );
}

fn a_frame_is_known_by_its_name<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        var frame = made('iframe', 'box', 'inner'), image = made('img', '', 'inner');
        var log = [window[0] === frame.contentWindow, inner === frame.contentWindow, box === frame];
        frame.remove();
        log.push(inner === image, typeof box, window[0]);
        console.log(log.join());
        "#,
    );
    assert_eq!(lines, ["true,true,true,true,undefined,"]);
}

fn a_frame_of_another_site_has_no_name_here<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        var frame = document.createElement('iframe');
        frame.setAttribute('sandbox', 'allow-scripts');
        frame.name = 'stranger';
        frame.srcdoc = '<p>elsewhere</p>';
        document.body.appendChild(frame);
        var other = made('iframe', '', 'friend');
        setTimeout(function () {
          console.log([window.length, 'stranger' in window, typeof stranger,
            friend === other.contentWindow].join());
        }, 5);
        "#,
    );
    assert_eq!(lines, ["2,false,undefined,true"]);
}

fn the_window_has_its_own_interface<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        var names = Object.getPrototypeOf(Window.prototype), log = [];
        log.push(String(window), window instanceof Window, window.constructor === Window,
          Object.getPrototypeOf(window) === Window.prototype,
          Object.prototype.toString.call(names), Object.getPrototypeOf(names) === EventTarget.prototype,
          Object.getPrototypeOf(Window) === EventTarget, 'Window' in Object.keys(window));
        try { new Window(); } catch (e) { log.push(e instanceof TypeError); }
        console.log(log.join());
        window.first = 'own';
        Window.prototype.second = 'kept';
        EventTarget.prototype.third = 'far';
        var placed = ['first', 'second', 'third'].map(function (id) { return made('p', id); });
        console.log([first, second, third, names.first === placed[0], names.second === placed[1],
          names.third, Reflect.set(names, 'first', 1), Reflect.deleteProperty(names, 'first')].join());
        delete EventTarget.prototype.third;
        var frame = made('iframe');
        console.log([frame.contentWindow instanceof Window,
          frame.contentWindow instanceof frame.contentWindow.Window,
          frame.contentWindow.Window !== Window].join());
        "#,
    );
    assert_eq!(
        lines,
        [
            "[object Window],true,true,true,[object WindowProperties],true,true,false,true",
            "own,kept,far,true,true,far,false,false",
            "false,true,true"
        ]
    );
}

fn markup_makes_names_too<E: ScriptEngine>() {
    let lines = console::<E>(
        EMPTY,
        r#"
        document.body.innerHTML = '<p id=a></p><form name=b><input id=c></form>';
        var log = [a.localName, b.localName, c.localName, document.getElementById('c') === c];
        document.body.innerHTML = '<p id=c></p>';
        log.push(typeof a, typeof b, c.localName);
        console.log(log.join());
        "#,
    );
    assert_eq!(lines, ["p,form,input,true,undefined,undefined,p"]);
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
    an_element_is_known_by_its_id_while_it_is_in_the_page
    some_elements_are_known_by_their_name
    several_elements_make_a_live_collection
    what_the_window_already_has_comes_first
    a_frame_is_known_by_its_name
    a_frame_of_another_site_has_no_name_here
    the_window_has_its_own_interface
    markup_makes_names_too
}
