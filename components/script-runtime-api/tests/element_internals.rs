//! Custom elements that act as form controls, and what they say of themselves.
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn page<E: ScriptEngine>(body: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(&format!(
        "<!doctype html><html><head></head><body>{body}</body></html>"
    )));
    rt.eval(
        r#"
        function by(id) { return document.getElementById(id); }
        function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
        function say() { console.log(Array.from(arguments, String).join('|')); }
        class Field extends HTMLElement {
          static formAssociated = true;
          constructor() { super(); this.i = this.attachInternals(); }
          formAssociatedCallback(form) { say(this.id, 'form', form && form.id); }
          formDisabledCallback(is) { say(this.id, 'disabled', is); }
          formResetCallback() { say(this.id, 'reset', this.i.form.elements[0].value); }
        }
        class Plain extends HTMLElement {
          constructor() { super(); this.i = this.attachInternals(); }
        }
        customElements.define('a-field', Field);
        customElements.define('a-plain', Plain);
        "#,
    )
    .expect("helpers");
    rt.run_microtasks();
    rt
}

fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> Vec<String> {
    rt.eval(source).expect("script");
    rt.run_microtasks();
    std::mem::take(&mut rt.host().borrow_mut().console)
}

fn internals_are_given_once<E: ScriptEngine>() {
    let mut rt = page::<E>("<a-late id=late></a-late>");
    let said = run(
        &mut rt,
        r#"
        var ask = function(element) { return refused(function() { element.attachInternals(); }); };
        say(by('late').constructor.name, ask(by('late')), ask(document.createElement('div')), ask(new Field()));
        customElements.define('a-late', class extends HTMLElement {
          constructor() { super(); this.shadow = this.attachShadow({ mode: 'closed' }); }
        });
        var internals = by('late').attachInternals();
        say(internals instanceof ElementInternals, internals.shadowRoot === by('late').shadow, by('late').shadowRoot, ask(by('late')));
        customElements.define('no-internals', class extends HTMLElement { static disabledFeatures = ['internals']; });
        say(ask(document.createElement('no-internals')));
        var early = document.createElement('a-early'), root = early.attachShadow({ mode: 'open' });
        customElements.define('a-early', class extends HTMLElement {
          constructor() { super(); this.i = this.attachInternals(); }
        });
        customElements.upgrade(early);
        say(early.i.shadowRoot, early.shadowRoot === root);
        var plain = new Plain().i;
        say(['form', 'willValidate', 'validity', 'validationMessage', 'labels'].map(function(name) {
          return refused(function() { plain[name]; });
        }).join() === Array(5).fill('NotSupportedError').join());
        say(refused(function() { plain.setFormValue(''); }), refused(function() { plain.setFormValue(); }));
        var runs = 0;
        customElements.define('a-count', class extends HTMLElement { constructor() { super(); runs++; } });
        new (customElements.get('a-count')); document.createElement('a-count'); say(runs);
        say(refused(function() { new ElementInternals(); }), refused(function() { Field.prototype.attachInternals.call({}); }));
        "#,
    );
    assert_eq!(
        said,
        [
            "HTMLElement|NotSupportedError|NotSupportedError|NotSupportedError",
            "true|true|null|NotSupportedError",
            "NotSupportedError",
            "null|true",
            "true",
            "NotSupportedError|TypeError",
            "2",
            "TypeError|TypeError",
        ]
    );
}

fn a_field_gives_its_value_to_the_form<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<form id=f><input name=a value=1><a-field id=x name=n></a-field><a-field id=y></a-field></form>",
    );
    let said = run(
        &mut rt,
        r#"
        var sent = function() {
          return Array.from(new FormData(by('f')), function(pair) {
            return pair[0] + '=' + (pair[1] instanceof File ? pair[1].name + ':' + pair[1].size : pair[1]);
          }).join('&');
        };
        var x = by('x').i, y = by('y').i;
        say(sent());
        x.setFormValue('one', 'state'); y.setFormValue('unnamed'); say(sent());
        x.setFormValue(new File(['abc'], 'f.txt')); say(sent());
        var list = new FormData(); list.append('p', 'q'); list.append('p', 'r');
        y.setFormValue(list); list.append('p', 'later'); say(sent());
        x.setFormValue(new FormData()); say(sent());
        x.setFormValue(''); say(sent());
        by('x').setAttribute('disabled', ''); say(sent()); by('x').removeAttribute('disabled');
        x.setFormValue(null); y.setFormValue(undefined); say(sent());
        say(x.form === by('f'), Array.from(by('f').elements, function(field) { return field.id; }).join());
        "#,
    );
    assert_eq!(
        said,
        [
            "x|form|f",
            "y|form|f",
            "a=1",
            "a=1&n=one",
            "a=1&n=f.txt:3",
            "a=1&n=f.txt:3&p=q&p=r",
            "a=1&p=q&p=r",
            "a=1&n=&p=q&p=r",
            "x|disabled|true",
            "a=1&p=q&p=r",
            "x|disabled|false",
            "a=1",
            "true|,x,y",
        ]
    );
}

fn a_field_hears_of_its_form_and_whether_it_is_disabled<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<form id=f><fieldset id=s></fieldset></form><form id=g></form><a-field id=x form=g></a-field>",
    );
    let mut said = |source: &str| run(&mut rt, source);
    assert_eq!(said("var x = by('x'), s = by('s');"), ["x|form|g"]);
    assert_eq!(
        said("s.append(x); x.removeAttribute('form');"),
        ["x|form|f"]
    );
    assert_eq!(
        said("s.disabled = true; x.setAttribute('disabled', ''); s.disabled = false;"),
        ["x|disabled|true"]
    );
    assert_eq!(
        said("x.removeAttribute('disabled'); say('between'); x.remove();"),
        ["x|disabled|false", "between", "x|form|null"]
    );
    assert_eq!(
        said("x.setAttribute('form', 'h'); document.body.append(x);"),
        [""; 0]
    );
    assert_eq!(said("by('g').id = 'h';"), ["x|form|h"]);
    assert_eq!(said("by('h').id = 'g';"), ["x|form|null"]);
    assert_eq!(
        said(
            "s.disabled = true; s.append(document.createElement('a-field')); s.lastChild.id = 'z';"
        ),
        ["|form|f", "|disabled|true"]
    );
    assert_eq!(
        said(
            "say(s.lastChild.matches(':disabled'), x.matches(':enabled'), new Plain().matches(':enabled'), Array.from(s.elements, function(field) { return field.id; }).join());"
        ),
        ["true|true|false|z"]
    );
}

fn a_field_says_whether_it_is_valid<E: ScriptEngine>() {
    let mut rt = page::<E>("<form id=f><a-field id=x><b id=in></b></a-field></form><p id=out></p>");
    let said = run(
        &mut rt,
        r#"
        var x = by('x'), i = x.i, v = i.validity;
        x.addEventListener('invalid', function(event) { say('invalid', event.cancelable, event.bubbles); });
        say(i.willValidate, v.valid, i.validationMessage === '', i.checkValidity(), x.matches(':valid'), v === i.validity, v instanceof ValidityState);
        say(refused(function() { i.setValidity({ badInput: true }); }), v.valid);
        i.setValidity({ tooLong: true, customError: 1 }, 'a\r\nb');
        say(v.tooLong, v.customError, v.badInput, v.valid, JSON.stringify(i.validationMessage), x.matches(':invalid'), by('f').matches(':invalid'));
        say(i.checkValidity(), by('f').checkValidity());
        say(refused(function() { i.setValidity({ badInput: true }, 'no', by('out')); }), refused(function() { i.setValidity({ badInput: true }, 'no', null); }));
        say(refused(function() { i.setValidity({ badInput: true }, 'no', by('in')); }));
        x.setAttribute('readonly', ''); say(i.willValidate, i.checkValidity(), i.validationMessage);
        x.removeAttribute('readonly');
        i.setValidity({}, 'gone'); say(v.valid, i.validationMessage === '', i.reportValidity(), by('f').reportValidity());
        "#,
    );
    assert_eq!(
        said,
        [
            "x|form|f",
            "true|true|true|true|true|true|true",
            "TypeError|true",
            "true|true|false|false|\"a\\nb\"|true|true",
            "invalid|true|false",
            "invalid|true|false",
            "false|false",
            "NotFoundError|TypeError",
            "done",
            "false|true|no",
            "true|true|true|true",
        ]
    );
}

fn a_field_has_labels_and_is_reset_after_the_others<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<form id=f><input value=first><label id=l><a-field id=x></a-field></label><label id=m for=x></label></form>
         <label id=n><a-plain id=p></a-plain></label>",
    );
    let said = run(
        &mut rt,
        r#"
        var i = by('x').i, clicks = 0;
        say(i.labels instanceof NodeList, i.labels === i.labels, Array.from(i.labels, function(label) { return label.id; }).join());
        say(by('l').control.id, by('m').control.id, by('n').control);
        by('x').addEventListener('click', function() { clicks++; });
        by('m').click(); say(clicks);
        by('f').elements[0].value = 'other';
        by('f').reset(); say('after');
        "#,
    );
    assert_eq!(
        said,
        [
            "x|form|f",
            "true|true|l,m",
            "x|x|null",
            "1",
            "x|reset|first",
            "after"
        ]
    );
}

fn states_match_in_selectors<E: ScriptEngine>() {
    let mut rt = page::<E>("<a-plain id=p></a-plain>");
    let said = run(
        &mut rt,
        r#"
        var p = by('p'), states = p.i.states;
        var is = function(selector) { return p.matches(selector); };
        say(states === p.i.states, states.size, is(':state(open)'), states.add('open') === states, is(':state(open)'), is(':state(OPEN)'));
        states.add('open').add('a b').add('').add(1);
        say(states.size, states.has('1'), Array.from(states).join(), Array.from(states.keys()).length, Array.from(states.entries())[0].join('+'));
        say(document.querySelectorAll('a-plain:state(open):not(:state(shut))').length, states.delete('open'), states.delete('open'), is(':state(open)'));
        states.forEach(function(value, key, all) { say(value === key, all === states, this.word); }, { word: 'w' });
        states.clear(); say(states.size, is(':state(\\31)'));
        say(refused(function() { new CustomStateSet(); }), refused(function() { states.add(); }), Object.prototype.toString.call(states));
        say(refused(function() { is(':state()'); }), refused(function() { is(':state(a b)'); }));
        "#,
    );
    assert_eq!(
        said,
        [
            "true|0|false|true|true|false",
            "4|true|open,a b,,1|4|open+open",
            "1|true|false|false",
            "true|true|w",
            "true|true|w",
            "true|true|w",
            "0|false",
            "TypeError|TypeError|[object CustomStateSet]",
            "SyntaxError|SyntaxError",
        ]
    );
}

fn scripts_say_what_elements_are_to_assistive_technology<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<div id=d aria-label=x aria-labelledby='a nobody b'></div><i id=a></i><i id=b></i><a-plain id=p></a-plain>",
    );
    let said = run(
        &mut rt,
        r#"
        var d = by('d'), i = by('p').i, ids = function(list) { return list && list.map(function(node) { return node.id; }).join(); };
        say(d.role, d.ariaLabel, d.ariaHasPopup);
        d.role = 'button'; d.ariaLabel = null; d.ariaHasPopup = 'menu'; d.ariaPosInSet = 3;
        say(d.getAttribute('role'), d.hasAttribute('aria-label'), d.getAttribute('aria-haspopup'), d.getAttribute('aria-posinset'));
        say(ids(d.ariaLabelledByElements), d.ariaLabelledByElements === d.ariaLabelledByElements, d.ariaOwnsElements);
        d.ariaLabelledByElements = [by('b')];
        say(ids(d.ariaLabelledByElements), JSON.stringify(d.getAttribute('aria-labelledby')), Object.isFrozen(d.ariaLabelledByElements));
        by('b').remove(); say(ids(d.ariaLabelledByElements) === '');
        d.setAttribute('aria-labelledby', 'a'); say(ids(d.ariaLabelledByElements));
        d.ariaLabelledByElements = null; say(d.hasAttribute('aria-labelledby'), d.ariaLabelledByElements);
        d.ariaActiveDescendantElement = by('a'); say(d.ariaActiveDescendantElement.id, d.getAttribute('aria-activedescendant') === '');
        say(refused(function() { d.ariaOwnsElements = [{}]; }), refused(function() { d.ariaOwnsElements = 5; }), refused(function() { d.ariaActiveDescendantElement = 'a'; }));
        say(i.role, i.ariaLabel, i.ariaOwnsElements, i.ariaActiveDescendantElement);
        i.role = 'slider'; i.ariaValueNow = 4; i.ariaOwnsElements = [d]; i.ariaActiveDescendantElement = d;
        say(i.role, i.ariaValueNow, ids(i.ariaOwnsElements), i.ariaActiveDescendantElement.id, by('p').attributes.length);
        i.role = null; i.ariaOwnsElements = []; say(i.role, i.ariaOwnsElements.length);
        i.ariaOwnsElements = null; say(i.ariaOwnsElements);
        "#,
    );
    assert_eq!(
        said,
        [
            "null|x|null",
            "button|false|menu|3",
            "a,b|true|null",
            "b|\"\"|true",
            "true",
            "a",
            "false|null",
            "a|true",
            "TypeError|TypeError|TypeError",
            "null|null|null|null",
            "slider|4|d|d|1",
            "null|0",
            "null",
        ]
    );
}

macro_rules! on_both {
    ($($name:ident),* $(,)?) => {
        mod bole {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod vano {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

on_both!(
    internals_are_given_once,
    a_field_gives_its_value_to_the_form,
    a_field_hears_of_its_form_and_whether_it_is_disabled,
    a_field_says_whether_it_is_valid,
    a_field_has_labels_and_is_reset_after_the_others,
    states_match_in_selectors,
    scripts_say_what_elements_are_to_assistive_technology,
);
