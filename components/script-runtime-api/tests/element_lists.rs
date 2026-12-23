use std::time::{Duration, Instant};

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn page<E: ScriptEngine>(html: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(html));
    rt.eval("function ids(list) { return Array.from(list, function(e) { return e.id; }).join(); }")
        .expect("helper");
    rt
}

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str, expected: &str) {
    let value = rt.eval(source).expect(source);
    let value = rt.value_to_string(&value).expect("text");
    assert_eq!(value, expected, "{source}");
}

fn a_loop_over_a_long_list_reads_the_tree_once<E: ScriptEngine>() {
    let mut rt = page::<E>("<!doctype html><body><p id=list></p></body>");
    check(
        &mut rt,
        "var list = document.getElementById('list');
         for (var i = 0; i < 3000; i++) {
           var item = document.createElement('i');
           item.className = i % 3 ? 'plain' : 'plain third';
           list.appendChild(item);
         }
         function walk(items) {
           var seen = 0;
           for (var i = 0; i < items.length; i++) {
             if (items[i].localName === 'i') seen++;
           }
           return seen;
         }
         function walkChildren() {
           var seen = 0;
           for (var i = 0; i < list.children.length; i++) {
             if (list.children[i].localName === 'i') seen++;
           }
           return seen;
         }
         'ready'",
        "ready",
    );
    let started = Instant::now();
    check(&mut rt, "walk(document.getElementsByTagName('i'))", "3000");
    check(
        &mut rt,
        "walk(document.getElementsByTagNameNS('*', 'i'))",
        "3000",
    );
    check(
        &mut rt,
        "walk(document.getElementsByClassName('third'))",
        "1000",
    );
    check(&mut rt, "walkChildren()", "3000");
    assert!(started.elapsed() < Duration::from_secs(60));
}

fn lists_follow_the_tree<E: ScriptEngine>() {
    let mut rt =
        page::<E>("<!doctype html><body><p id=p><b id=a></b><i id=x></i><b id=b></b></p></body>");
    check(
        &mut rt,
        "var p = document.getElementById('p');
         var tags = p.getElementsByTagName('b'), named = p.getElementsByTagNameNS('*', 'b');
         function make(id) { var e = document.createElement('b'); e.id = id; return e; }
         function read() { return [ids(tags), ids(named), ids(p.children)].join('|'); }
         read()",
        "a,b|a,b|a,x,b",
    );
    for (change, expected) in [
        ("p.appendChild(make('c'))", "a,b,c|a,b,c|a,x,b,c"),
        (
            "p.insertBefore(make('d'), p.firstChild)",
            "d,a,b,c|d,a,b,c|d,a,x,b,c",
        ),
        (
            "p.replaceChild(make('e'), document.getElementById('a'))",
            "d,e,b,c|d,e,b,c|d,e,x,b,c",
        ),
        (
            "document.getElementById('x').innerHTML = '<b id=f></b>'",
            "d,e,f,b,c|d,e,f,b,c|d,e,x,b,c",
        ),
        (
            "p.appendChild(document.getElementById('d'))",
            "e,f,b,c,d|e,f,b,c,d|e,x,b,c,d",
        ),
        ("p.remove()", "e,f,b,c,d|e,f,b,c,d|e,x,b,c,d"),
        ("p.removeChild(p.firstChild)", "f,b,c,d|f,b,c,d|x,b,c,d"),
        (
            "document.implementation.createDocument(null, 'root').documentElement.appendChild(p)",
            "f,b,c,d|f,b,c,d|x,b,c,d",
        ),
        ("p.lastElementChild.remove()", "f,b,c|f,b,c|x,b,c"),
        ("p.textContent = ''", "||"),
    ] {
        check(&mut rt, &format!("{change}; read()"), expected);
    }
}

fn a_list_may_shrink_while_it_is_read<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<!doctype html><body><b class=k></b><b class=k></b><b class=k></b><b class=k></b></body>",
    );
    check(
        &mut rt,
        "var list = document.getElementsByClassName('k'), rounds = 0;
         while (list.length) { list[0].classList.remove('k'); rounds++; }
         rounds",
        "4",
    );
    check(
        &mut rt,
        "var all = document.getElementsByTagName('b'); rounds = 0;
         while (all.length) { all[0].remove(); rounds++; }
         rounds",
        "4",
    );
}

fn class_lists_follow_the_attribute<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<!doctype html><body><i id=a class='one two'></i><i id=b class=one></i><i id=c></i></body>",
    );
    check(
        &mut rt,
        "function id(name) { return document.getElementById(name); }
         var one = document.getElementsByClassName('one');
         var both = document.getElementsByClassName(' two\\tone ');
         function read() { return [ids(one), ids(both)].join('|'); }
         read()",
        "a,b|a",
    );
    for (change, expected) in [
        ("id('c').className = 'two one'", "a,b,c|a,c"),
        ("id('b').classList.add('two')", "a,b,c|a,b,c"),
        ("id('a').removeAttribute('class')", "b,c|b,c"),
        (
            "id('a').setAttributeNS('urn:other', 'class', 'one two')",
            "b,c|b,c",
        ),
        ("id('c').getAttributeNode('class').value = 'one'", "b,c|b"),
        ("id('b').setAttribute('class', 'One')", "c|"),
    ] {
        check(&mut rt, &format!("{change}; read()"), expected);
    }
}

fn class_names_are_compared_as_the_document_asks<E: ScriptEngine>() {
    let source = "[ids(document.getElementsByClassName('NAME')),
        ids(document.getElementsByClassName('\\u212a')),
        ids(document.getElementsByClassName('\\u00a0')),
        ids(document.getElementsByClassName('\\f\\r\\n ')),
        document.getElementsByClassName('').length].join('|')";
    let body = "<body><i id=a class=name></i><i id=b class=NAME></i><i id=k class=k></i>
        <i id=kelvin class='\u{212a}'></i><i id=space class='\u{a0}'></i></body>";
    let mut standard = page::<E>(&format!("<!doctype html>{body}"));
    check(&mut standard, source, "b|kelvin|space||0");
    let mut quirks = page::<E>(body);
    check(&mut quirks, source, "a,b|kelvin|space||0");
}

fn children_is_one_list_for_each_parent<E: ScriptEngine>() {
    let mut rt = page::<E>("<!doctype html><body>text<b id=a></b>text<b id=b></b>text</body>");
    check(
        &mut rt,
        "document.body.children === document.body.children",
        "true",
    );
    check(
        &mut rt,
        "[document.body.firstElementChild.id, document.body.lastElementChild.id,
          document.body.childElementCount, document.children[0] === document.documentElement].join()",
        "a,b,2,true",
    );
    check(
        &mut rt,
        "var empty = document.createDocumentFragment();
         [empty.firstElementChild, empty.lastElementChild, empty.childElementCount,
          empty.children.length].join('|')",
        "||0|0",
    );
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
    a_loop_over_a_long_list_reads_the_tree_once,
    lists_follow_the_tree,
    a_list_may_shrink_while_it_is_read,
    class_lists_follow_the_attribute,
    class_names_are_compared_as_the_document_asks,
    children_is_one_list_for_each_parent,
);
