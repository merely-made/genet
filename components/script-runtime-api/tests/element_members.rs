use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn console<E: ScriptEngine>(body: &str, source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(&format!(
        "<!doctype html><html><head></head><body>{body}</body></html>"
    )));
    rt.eval(
        r#"
        function by(id) { return document.getElementById(id); }
        function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
        function ids(list) { return Array.from(list, function(item) { return item.id || item.localName; }).join(' '); }
        function say() { console.log(Array.from(arguments, String).join('|')); }
        "#,
    )
    .expect("helpers");
    rt.eval(source).expect("script");
    rt.run_microtasks();
    let out = rt.host().borrow().console.clone();
    out
}

fn closest_climbs_to_the_first_match<E: ScriptEngine>() {
    let lines = console::<E>(
        "<div id=a class=x><div id=b><p id=c class=x><b id=d>t</b></p></div></div>",
        r#"
        var d = by('d');
        say(d.closest('b').id, d.closest('.x').id, d.closest('div > .x').id, d.closest('div').id,
          d.closest('i'), d.closest(':scope').id, d.closest(':has(> :scope)').id);
        say(refused(function() { d.closest('['); }), refused(function() { d.closest(); }),
          d.webkitMatchesSelector('p b'), Element.prototype.closest.length);
        "#,
    );
    assert_eq!(lines, ["d|c|c|b|null|d|c", "SyntaxError|TypeError|true|1"]);
}

fn namespaces_are_looked_up_from_any_node<E: ScriptEngine>() {
    let lines = console::<E>(
        "<p id=p>t</p>",
        r#"
        var root = document.createElementNS('urn:a', 'x:root');
        root.setAttributeNS('http://www.w3.org/2000/xmlns/', 'xmlns:y', 'urn:y');
        root.setAttributeNS('http://www.w3.org/2000/xmlns/', 'xmlns', 'urn:default');
        var text = root.appendChild(document.createElement('i')).appendChild(document.createTextNode('t'));
        say(root.lookupNamespaceURI('x'), root.lookupNamespaceURI('y'), root.lookupNamespaceURI(null),
          text.lookupNamespaceURI(''), root.lookupPrefix('urn:y'), root.lookupPrefix('urn:none'),
          root.isDefaultNamespace('urn:default'), document.isDefaultNamespace('http://www.w3.org/1999/xhtml'),
          document.createDocumentFragment().lookupNamespaceURI(null), root.lookupNamespaceURI('xml'));
        say(by('p').firstChild.nextElementSibling, document.getElementsByName('none').length, document.visibilityState);
        "#,
    );
    assert_eq!(
        lines,
        [
            "urn:a|urn:y|urn:default|http://www.w3.org/1999/xhtml|y|null|true|true|null|http://www.w3.org/XML/1998/namespace",
            "null|0|visible"
        ]
    );
}

fn tables_make_and_drop_their_parts<E: ScriptEngine>() {
    let lines = console::<E>(
        "<table id=t><tfoot id=f><tr id=f1></tfoot><tbody id=b><tr id=r1><td id=c1><th id=c2><tr id=r2></tbody><thead id=h><tr id=h1></thead></table>",
        r#"
        var t = by('t'), rows = t.rows;
        say(ids(rows), rows === t.rows, ids(t.tBodies), t.tHead.id, t.tFoot.id, t.caption);
        say(by('r2').rowIndex, by('r2').sectionRowIndex, by('c2').cellIndex, by('h1').rowIndex, by('f1').rowIndex);
        t.insertRow(1).id = 'n1'; t.insertRow().id = 'n2'; by('b').insertRow(0).id = 'n3';
        by('r1').insertCell(1).id = 'n4';
        say(ids(rows), ids(by('b').rows), ids(by('r1').cells), by('n2').parentNode.id);
        t.deleteRow(0); by('b').deleteRow(-1); by('r1').deleteCell(0);
        say(ids(rows), ids(by('r1').cells));
        say(refused(function() { t.insertRow(9); }), refused(function() { t.deleteRow(9); }), refused(function() { t.deleteRow(); }));
        var caption = t.createCaption();
        say(caption === t.createCaption(), t.firstChild === caption, t.createTBody().previousElementSibling.id);
        t.deleteTHead(); t.deleteTFoot(); t.deleteCaption();
        say(t.tHead, t.tFoot, t.caption);
        say(refused(function() { t.tHead = document.createElement('tbody'); }), refused(function() { t.tHead = document.body; }));
        var empty = document.createElement('table');
        empty.insertRow().insertCell();
        say(empty.outerHTML, document.createElement('tr').rowIndex, empty.rows[0].cells[0].cellIndex);
        "#,
    );
    assert_eq!(
        lines,
        [
            "h1 r1 r2 f1|true|b|h|f|null",
            "2|1|1|0|3",
            "h1 n3 n1 r1 r2 f1 n2|n3 n1 r1 r2|c1 n4 c2|f",
            "n3 n1 r1 f1 n2|n4 c2",
            "IndexSizeError|IndexSizeError|TypeError",
            "true|true|b",
            "null|null|null",
            "HierarchyRequestError|TypeError",
            "<table><tbody><tr><td></td></tr></tbody></table>|-1|0"
        ]
    );
}

fn forms_list_their_controls<E: ScriptEngine>() {
    let lines = console::<E>(
        "<form id=f><input id=a name=n><input id=b name=n type=radio value=1><input id=c name=r type=radio value=2 checked>\
         <input id=i type=image name=pic><fieldset id=s name=set><legend id=l>x</legend><select id=o name=pick></select></fieldset>\
         <output id=u name=out></output><img id=m name=photo></form><button id=z form=f></button>",
        r#"
        var f = by('f'), all = f.elements;
        say(ids(all), all === f.elements, f.length, all instanceof HTMLFormControlsCollection, all instanceof HTMLCollection);
        say(f[0].id, f[99], ids(f), f.pick.id, f.photo.id, f.pic, all.pick.id, all.photo);
        say(f.n instanceof RadioNodeList, ids(f.n), f.r.id, all.namedItem('n').length, all.namedItem('none'));
        var radios = document.createElement('form');
        radios.innerHTML = '<input type=radio name=q value=1><input type=radio name=q value=2 checked>';
        var q = radios.q;
        say(q.value, (q.value = '1', radios[0].checked), q.value);
        say(ids(by('s').elements), by('s').type, by('l').form.id, 'pick' in f, 'nope' in f);
        f.pick.name = 'renamed';
        say(f.pick.id, f.renamed.id, all.pick);
        by('o').remove();
        say(f.pick, f.renamed);
        f.extra = 7; f.action = '/go';
        say(f.extra, f.getAttribute('action'), Object.keys(f).slice(0, 3), f.id, f.localName, f.nodeType);
        "#,
    );
    assert_eq!(
        lines,
        [
            "a b c s o u z|true|7|true|true",
            "a|undefined|a b c s o u z|o|m|undefined|o|undefined",
            "true|a b|c|2|null",
            "2|true|1",
            "o|fieldset|f|true|false",
            "o|o|undefined",
            "undefined|undefined",
            "7|/go|0,1,2|f|form|1"
        ]
    );
}

fn selects_hold_a_list_of_options<E: ScriptEngine>() {
    let lines = console::<E>(
        "<form id=f><select id=s><option id=a value=1>one<optgroup id=g><option id=b name=two selected>two</optgroup></select></form>\
         <input id=i list=d><datalist id=d><option id=x><option id=y></datalist>",
        r#"
        var s = by('s'), list = s.options;
        say(ids(list), list === s.options, list instanceof HTMLOptionsCollection, s.length, s[1].id, s[2], ids(s), s.type);
        say(ids(s.selectedOptions), list.selectedIndex, list.two.id, s.two, by('b').index, by('b').form.id);
        list.length = 4; say(s.length, s.innerHTML.length > 0, s.lastChild.localName);
        list[5] = new Option('late'); say(s.length, s[5].text);
        s[0] = new Option('first', 'f'); say(s[0].value, by('a'));
        list[0] = null; say(s.length, s[0].id);
        s.length = 1; say(ids(s), refused(function() { 'use strict'; list[0] = 'text'; }));
        list.add(new Option('n', 'n'), 0); say(s[0].value, by('b').index);
        list.remove(0); say(s.length); list.selectedIndex = -1; say(s.selectedIndex, s.selectedOptions.length);
        s.multiple = true; say(s.type, by('i').list.id, ids(by('d').options));
        "#,
    );
    assert_eq!(
        lines,
        [
            "a b|true|true|2|b|undefined|a b|select-one",
            "b|1|b|undefined|1|f",
            "4|true|option",
            "6|late",
            "f|null",
            "5|b",
            "b|TypeError",
            "n|1",
            "1",
            "-1|0",
            "select-multiple|d|x y"
        ]
    );
}

fn inputs_count_and_step<E: ScriptEngine>() {
    let lines = console::<E>(
        "<input id=n type=number value=3 step=2 min=0><input id=d type=date value=2026-12-26><input id=t value=x>",
        r#"
        var n = by('n'), d = by('d'), t = by('t');
        say(n.valueAsNumber, d.valueAsNumber, d.valueAsDate.toISOString(), n.valueAsDate, t.valueAsNumber);
        n.stepUp(); say(n.value); n.stepUp(3); say(n.value); n.stepDown(); say(n.value); n.stepDown(20); say(n.value);
        d.stepUp(7); say(d.value); d.valueAsDate = new Date(0); say(d.value); d.valueAsDate = null; say(d.value === '');
        d.valueAsNumber = 86400000; say(d.value); n.valueAsNumber = NaN; say(n.value === '');
        say(refused(function() { t.stepUp(); }), refused(function() { t.valueAsNumber = 1; }),
          refused(function() { n.valueAsDate = new Date(0); }), refused(function() { n.valueAsNumber = Infinity; }));
        "#,
    );
    assert_eq!(
        lines,
        [
            "3|1798243200000|2026-12-26T00:00:00.000Z|null|NaN",
            "4",
            "10",
            "8",
            "0",
            "2027-01-02",
            "1970-01-01",
            "true",
            "1970-01-02",
            "true",
            "InvalidStateError|InvalidStateError|InvalidStateError|TypeError"
        ]
    );
}

fn outputs_remember_their_default<E: ScriptEngine>() {
    let lines = console::<E>(
        "<form id=f><output id=o>first</output><progress id=p value=3 max=4></progress></form>",
        r#"
        var o = by('o'), p = by('p');
        o.value = 'now'; say(o.textContent, o.defaultValue, o.type);
        by('f').reset(); say(o.value); o.defaultValue = 'second'; say(o.value);
        say(p.value, p.position, (p.value = 9, p.value), p.getAttribute('value'), document.createElement('progress').position);
        "#,
    );
    assert_eq!(
        lines,
        ["now|first|output", "first", "second", "3|0.75|4|9|-1"]
    );
}

fn nothing_private_is_left_behind<E: ScriptEngine>() {
    let lines = console::<E>(
        "",
        r#"
        say(['__domKit', '__closest', '__tableParts', '__formControlEach', '__inputNumber']
          .filter(function(name) { return name in globalThis; }).length);
        say(Object.getOwnPropertyDescriptor(HTMLTableElement.prototype, 'insertRow').enumerable,
          HTMLTableElement.prototype.insertRow.length, HTMLTableElement.prototype.deleteRow.name,
          Object.prototype.toString.call(document.createElement('form').elements),
          refused(function() { HTMLTableElement.prototype.rows; }), refused(function() { new RadioNodeList(); }));
        "#,
    );
    assert_eq!(
        lines,
        [
            "0",
            "true|0|deleteRow|[object HTMLFormControlsCollection]|TypeError|TypeError"
        ]
    );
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
    closest_climbs_to_the_first_match
    namespaces_are_looked_up_from_any_node
    tables_make_and_drop_their_parts
    forms_list_their_controls
    selects_hold_a_list_of_options
    inputs_count_and_step
    outputs_remember_their_default
    nothing_private_is_left_behind
}
