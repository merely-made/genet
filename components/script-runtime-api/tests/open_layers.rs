use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;
use script_runtime_api::{FormKeyModifiers, Runtime};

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
        function shown() {
          return Array.from(document.querySelectorAll(':popover-open, dialog[open]'), function(node) {
            return node.id + (node.matches(':modal') ? '!' : '');
          }).join(' ');
        }
        function listen(id, types) {
          types.split(' ').forEach(function(type) {
            by(id).addEventListener(type, function(event) {
              say(id, type, event.oldState || event.command || '-', event.newState || '-',
                event.source ? event.source.id : event.source, event.cancelable);
            });
          });
        }
        "#,
    )
    .expect("helpers");
    rt
}

fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) {
    rt.eval(source).expect("script");
    settle(rt);
}

fn settle<E: ScriptEngine>(rt: &mut Runtime<E>) {
    rt.run_microtasks();
    for _ in 0..3 {
        rt.run_timers(100, 0.0).expect("tasks");
        rt.run_microtasks();
    }
}

fn said<E: ScriptEngine>(rt: &Runtime<E>) -> Vec<String> {
    std::mem::take(&mut rt.host().borrow_mut().console)
}

fn click<E: ScriptEngine>(rt: &mut Runtime<E>, id: &str) {
    let node = {
        let host = rt.host().borrow();
        host.dom
            .element_by_id(host.dom.document(), id)
            .expect("the element to click")
    };
    rt.dispatch_form_activation(node.raw(), None)
        .expect("click");
    settle(rt);
}

fn escape<E: ScriptEngine>(rt: &mut Runtime<E>) {
    for down in [true, false] {
        rt.dispatch_focused_key("Escape", down, false, FormKeyModifiers::default())
            .expect("key");
    }
    settle(rt);
}

fn dialogs_open_and_close_with_their_events<E: ScriptEngine>() {
    let mut rt = page::<E>("<button id=before></button><dialog id=d><input id=i></dialog>");
    run(
        &mut rt,
        r#"
        var d = by('d');
        listen('d', 'beforetoggle toggle cancel close');
        by('before').focus();
        d.showModal();
        say(shown(), d.open, document.activeElement.id, refused(function() { d.show(); }), refused(function() { d.showModal(); }));
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "d|beforetoggle|closed|open|null|true",
            "d!|true|i|InvalidStateError|done",
            "d|toggle|closed|open|null|false",
        ]
    );
    run(
        &mut rt,
        "d.close('answer'); say(shown(), d.open, d.returnValue, document.activeElement.id); d.close('again'); say(d.returnValue);",
    );
    assert_eq!(
        said(&rt),
        [
            "d|beforetoggle|open|closed|null|false",
            "|false|answer|before",
            "answer",
            "d|toggle|open|closed|null|false",
            "d|close|-|-|undefined|false",
        ]
    );
    run(
        &mut rt,
        r#"
        d.show(); say(shown(), refused(function() { d.showModal(); }));
        d.removeAttribute('open'); say(shown());
        say(refused(function() { document.createElement('dialog').showModal(); }));
        d.showModal(); d.remove(); say(d.open, d.matches(':modal')); document.body.append(d); say(shown());
        "#,
    );
    let lines = said(&rt);
    let lines: Vec<_> = lines
        .iter()
        .filter(|line| !line.contains("toggle"))
        .collect();
    assert_eq!(
        lines,
        [
            "d|InvalidStateError",
            "",
            "InvalidStateError",
            "true|false",
            "d"
        ]
    );
}

fn escape_asks_a_dialog_to_close<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<dialog id=d><button id=b></button></dialog><dialog id=n closedby=none>t</dialog>",
    );
    run(
        &mut rt,
        "listen('d', 'cancel close'); by('d').showModal(); say(by('d').closedBy, by('n').closedBy);",
    );
    escape(&mut rt);
    run(&mut rt, "say(shown()); by('n').showModal();");
    escape(&mut rt);
    run(
        &mut rt,
        "say(shown()); by('n').requestClose('r'); say(shown(), by('n').returnValue);",
    );
    assert_eq!(
        said(&rt),
        [
            "closerequest|none",
            "d|cancel|-|-|undefined|false",
            "d|close|-|-|undefined|false",
            "",
            "n!",
            "|r"
        ]
    );
    run(
        &mut rt,
        "by('d').addEventListener('cancel', function(event) { event.preventDefault(); }); by('d').showModal();",
    );
    click(&mut rt, "b");
    escape(&mut rt);
    run(&mut rt, "say(shown());");
    escape(&mut rt);
    run(&mut rt, "say(shown());");
    assert_eq!(
        said(&rt),
        [
            "d|cancel|-|-|undefined|true",
            "d!",
            "d|cancel|-|-|undefined|false",
            "d|close|-|-|undefined|false",
            ""
        ]
    );
}

fn a_form_closes_its_dialog<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<dialog id=d><form method=dialog><button id=yes value=yes>y</button><button id=plain>p</button></form></dialog>",
    );
    run(&mut rt, "by('d').showModal();");
    click(&mut rt, "yes");
    run(
        &mut rt,
        "say(shown(), by('d').returnValue); by('d').showModal();",
    );
    click(&mut rt, "plain");
    run(&mut rt, "say(shown(), by('d').returnValue);");
    assert_eq!(said(&rt), ["|yes", "|yes"]);
}

fn popovers_stack_and_hide_each_other<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<div id=a popover>a<div id=b popover>b</div></div><div id=c popover>c</div><div id=m popover=manual>m</div><div id=h popover=hint>h</div><p id=p>",
    );
    run(
        &mut rt,
        r#"
        say(by('a').popover, by('m').popover, by('h').popover, by('p').popover);
        by('a').showPopover(); by('b').showPopover(); by('m').showPopover(); say(shown());
        by('h').showPopover(); say(shown());
        by('c').showPopover(); say(shown());
        by('c').hidePopover(); say(shown(), by('c').togglePopover(), by('c').togglePopover(), by('c').togglePopover(false));
        say(refused(function() { by('p').showPopover(); }), refused(function() { by('c').hidePopover(); }),
          refused(function() { document.createElement('div').hidePopover(); }));
        by('m').popover = 'auto'; say(shown());
        by('a').showPopover(); by('a').remove(); say(shown(), by('a'));
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "auto|manual|hint|null",
            "a b m",
            "a b m h",
            "c m",
            "m|true|false|false",
            "NotSupportedError|done|NotSupportedError",
            "",
            "|null",
        ]
    );
}

fn popovers_tell_before_and_after<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<button id=x popovertarget=a></button><div id=a popover><input id=i autofocus></div>",
    );
    run(
        &mut rt,
        "listen('a', 'beforetoggle toggle'); by('x').focus();",
    );
    click(&mut rt, "x");
    run(&mut rt, "say(shown(), document.activeElement.id);");
    assert_eq!(
        said(&rt),
        [
            "a|beforetoggle|closed|open|x|true",
            "a|toggle|closed|open|x|false",
            "a|i"
        ]
    );
    click(&mut rt, "x");
    run(&mut rt, "say(shown(), document.activeElement.id);");
    assert_eq!(
        said(&rt),
        [
            "a|beforetoggle|open|closed|x|false",
            "a|toggle|open|closed|x|false",
            "|x"
        ]
    );
    run(
        &mut rt,
        r#"
        by('a').addEventListener('beforetoggle', function(event) { event.preventDefault(); });
        by('a').showPopover(); say(shown());
        "#,
    );
    assert_eq!(said(&rt), ["a|beforetoggle|closed|open|null|true", ""]);
}

fn a_press_outside_and_escape_hide_popovers<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<div id=a popover>a<div id=b popover>b</div></div><div id=m popover=manual>m</div><p id=p>t</p><dialog id=d closedby=any>d</dialog>",
    );
    run(
        &mut rt,
        "by('m').showPopover(); by('a').showPopover(); by('b').showPopover();",
    );
    click(&mut rt, "b");
    run(&mut rt, "say(shown());");
    click(&mut rt, "a");
    run(&mut rt, "say(shown());");
    click(&mut rt, "p");
    run(
        &mut rt,
        "say(shown()); by('a').showPopover(); by('b').showPopover();",
    );
    escape(&mut rt);
    run(&mut rt, "say(shown());");
    escape(&mut rt);
    run(&mut rt, "say(shown()); by('d').show();");
    click(&mut rt, "d");
    run(&mut rt, "say(shown());");
    click(&mut rt, "p");
    run(&mut rt, "say(shown());");
    assert_eq!(said(&rt), ["a b m", "a m", "m", "a m", "m", "m d", "m"]);
}

fn buttons_send_commands<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<button id=o commandfor=d command=show-modal></button><dialog id=d><button id=c commandfor=d command=close value=v></button><button id=r commandfor=d command=request-close></button></dialog><button id=y commandfor=a command=--mine></button><button id=t commandfor=a command=Toggle-Popover></button><div id=a popover=manual></div><form id=f><button id=s></button><button id=n command=close></button></form>",
    );
    run(
        &mut rt,
        r#"
        listen('d', 'command'); listen('a', 'command');
        say(by('o').command, by('t').command, by('y').command, by('o').commandForElement.id, by('s').command,
          by('s').type, by('n').type, by('s').commandForElement, by('o').popoverTargetAction);
        "#,
    );
    for id in ["o", "c", "o", "r", "y", "t"] {
        click(&mut rt, id);
        run(&mut rt, "say(shown(), by('d').returnValue);");
    }
    assert_eq!(
        said(&rt),
        [
            "show-modal|toggle-popover|--mine|d||submit|button|null|toggle",
            "d|command|show-modal|-|o|true",
            "d!|",
            "d|command|close|-|c|true",
            "|v",
            "d|command|show-modal|-|o|true",
            "d!|v",
            "d|command|request-close|-|r|true",
            "|v",
            "a|command|--mine|-|y|true",
            "|v",
            "a|command|toggle-popover|-|t|true",
            "a|v",
        ]
    );
    run(
        &mut rt,
        r#"
        var button = document.createElement('button'), target = by('a');
        button.commandForElement = target; button.popoverTargetElement = target;
        say(button.outerHTML, button.commandForElement, button.popoverTargetElement);
        document.body.append(button); say(button.commandForElement === target);
        button.setAttribute('commandfor', ''); say(button.commandForElement);
        button.popoverTargetElement = null; say(button.outerHTML);
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "<button commandfor=\"\" popovertarget=\"\"></button>|null|null",
            "true",
            "null",
            "<button commandfor=\"\"></button>",
        ]
    );
}

fn watchers_close_in_order<E: ScriptEngine>() {
    let mut rt = page::<E>("<p id=p>t</p>");
    run(
        &mut rt,
        r#"
        function watch(name) {
          var watcher = new CloseWatcher();
          watcher.oncancel = function(event) { say(name, 'cancel', event.cancelable); };
          watcher.onclose = function() { say(name, 'close'); };
          return watcher;
        }
        var first = watch('first'), second = watch('second');
        say(navigator.userActivation.isActive, navigator.userActivation.hasBeenActive);
        "#,
    );
    click(&mut rt, "p");
    run(
        &mut rt,
        "say(navigator.userActivation.isActive, navigator.userActivation.hasBeenActive); var third = watch('third');",
    );
    escape(&mut rt);
    run(&mut rt, "say('escaped once');");
    escape(&mut rt);
    run(
        &mut rt,
        r#"
        var fourth = watch('fourth'); fourth.requestClose(); fourth.requestClose();
        var fifth = watch('fifth'); fifth.close(); var sixth = watch('sixth'); sixth.destroy(); sixth.close();
        var control = new AbortController(), seventh = new CloseWatcher({ signal: control.signal });
        seventh.onclose = function() { say('seventh'); }; control.abort(); seventh.close();
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "false|false",
            "true|true",
            "third|cancel|false",
            "third|close",
            "escaped once",
            "second|cancel|false",
            "second|close",
            "first|cancel|false",
            "first|close",
            "fourth|cancel|true",
            "fourth|close",
            "fifth|close",
        ]
    );
}

fn details_toggle_from_scripts<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<details id=a name=g open><summary id=s>a</summary></details><details id=b name=g><summary id=u>b</summary></details>",
    );
    settle(&mut rt);
    run(
        &mut rt,
        "listen('a', 'toggle'); listen('b', 'toggle'); by('b').open = true; say(by('a').open, by('b').open);",
    );
    click(&mut rt, "s");
    run(&mut rt, "say(by('a').open, by('b').open);");
    assert_eq!(
        said(&rt),
        [
            "false|true",
            "b|toggle|closed|open|null|false",
            "a|toggle|open|closed|null|false",
            "a|toggle|closed|open|null|false",
            "b|toggle|open|closed|null|false",
            "true|false",
        ]
    );
}

fn details_of_one_name_take_turns<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<details id=a name=g open></details><details id=b name=g open></details><div id=box></div>",
    );
    run(
        &mut rt,
        r#"
        function opened() {
          return Array.from(document.querySelectorAll('details[open]'), function(node) { return node.id; }).join('');
        }
        listen('a', 'toggle'); listen('b', 'toggle'); say(opened());
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "a",
            "a|toggle|closed|open|null|false",
            "b|toggle|closed|closed|null|false",
        ]
    );
    run(
        &mut rt,
        r#"
        by('box').innerHTML = '<details id=c name=g open></details><details id=d name=h open></details><details id=e name=h open></details>';
        say(opened());
        by('d').name = 'g'; say(opened());
        by('a').remove(); by('c').open = true; say(opened());
        document.body.append(Object.assign(document.createElement('details'), { id: 'f', name: 'g', open: true }));
        say(opened());
        by('c').open = false; by('f').open = true; by('b').setAttribute('open', ''); say(opened());
        "#,
    );
    assert_eq!(
        said(&rt),
        ["ad", "a", "c", "c", "b", "b|toggle|closed|open|null|false"]
    );
}

fn a_popover_that_loses_its_attribute_while_it_opens_hides_quietly<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<button id=before></button><div id=p popover><button id=i autofocus></button></div>",
    );
    run(
        &mut rt,
        r#"
        listen('p', 'beforetoggle toggle');
        by('before').focus();
        by('i').onfocus = function() { say('focus', shown()); by('p').removeAttribute('popover'); say(shown()); };
        by('p').showPopover(); say('after', shown());
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "p|beforetoggle|closed|open|null|true",
            "focus|p",
            "",
            "after|",
            "p|toggle|closed|open|null|false",
        ]
    );
}

fn a_dialog_whose_attribute_went_can_open_again<E: ScriptEngine>() {
    let mut rt = page::<E>("<dialog id=d></dialog><dialog id=e autofocus><input></dialog>");
    run(
        &mut rt,
        r#"
        var d = by('d'), e = by('e');
        d.showModal(); e.showModal(); say(shown(), document.activeElement.id);
        d.removeAttribute('open'); say(shown(), refused(function() { d.showModal(); }), shown(), document.activeElement.id);
        d.close(); say(shown(), document.activeElement.id);
        "#,
    );
    assert_eq!(said(&rt), ["d! e!|e", "e!|done|d! e!|d", "e!|e"]);
}

fn inputs_of_every_kind_leave_a_form_its_popovers<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<form><input id=r type=reset popovertarget=p><input id=b type=button popovertarget=p></form><div id=p popover></div>",
    );
    click(&mut rt, "r");
    run(&mut rt, "say(shown());");
    click(&mut rt, "b");
    run(&mut rt, "say(shown());");
    assert_eq!(said(&rt), ["", "p"]);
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
    dialogs_open_and_close_with_their_events,
    escape_asks_a_dialog_to_close,
    a_form_closes_its_dialog,
    popovers_stack_and_hide_each_other,
    popovers_tell_before_and_after,
    a_press_outside_and_escape_hide_popovers,
    buttons_send_commands,
    watchers_close_in_order,
    details_toggle_from_scripts,
    details_of_one_name_take_turns,
    a_popover_that_loses_its_attribute_while_it_opens_hides_quietly,
    a_dialog_whose_attribute_went_can_open_again,
    inputs_of_every_kind_leave_a_form_its_popovers,
);
