use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngineLive;
use script_runtime_api::{FormKeyModifiers, NoScriptLoader, Runtime};

fn fixture<E: ScriptEngineLive>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://focus.test/page").unwrap();
    rt.parse_document_interleaved(
        r#"<body><label id=l for=a>label</label><input id=a>
        <button id=b tabindex=2>b</button><button id=c tabindex=1>c</button>
        <div inert><button id=d tabindex=1>d</button></div>
        <div id=h></div></body>"#,
        &NoScriptLoader,
    );
    eval(
        &mut rt,
        "var log=[]; for (var id of ['l','a','b','c','d','h']) window[id]=document.getElementById(id)",
    );
    rt
}

fn eval<E: ScriptEngineLive>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt
        .eval(source)
        .unwrap_or_else(|e| panic!("{}: {source}", rt.describe_error(&e)));
    rt.value_to_string(&value).unwrap()
}

fn tab<E: ScriptEngineLive>(rt: &mut Runtime<E>, shift: bool) {
    for down in [true, false] {
        rt.dispatch_focused_key(
            "Tab",
            down,
            false,
            FormKeyModifiers {
                shift,
                ..Default::default()
            },
        )
        .unwrap();
    }
}

fn traversal<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        for (let kind of ['keydown','keyup','focus','focusin','blur','focusout']) {
            document.addEventListener(kind,e=>log.push([kind,e.target.id,e.relatedTarget?.id||'',e.isTrusted].join(':')),true);
        }"#,
    );
    tab(&mut rt, false);
    tab(&mut rt, false);
    assert_eq!(
        eval(&mut rt, "log.join('|')"),
        "keydown:::true|focus:c::true|focusin:c::true|keyup:c::true|keydown:c::true|blur:c:b:true|focusout:c:b:true|focus:b:c:true|focusin:b:c:true|keyup:b::true"
    );
    tab(&mut rt, true);
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "c");
    eval(&mut rt, "c.onkeydown=e=>e.preventDefault()");
    tab(&mut rt, false);
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "c");
    eval(
        &mut rt,
        "c.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',bubbles:true}))",
    );
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "c");
}

fn keys<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        l.hidden = true; l.tabIndex = 0; l.focus(); d.focus();
        for (let kind of ['keydown','keypress','keyup']) a.addEventListener(kind,e=>{
          log.push([e.type,e.key,e.code,e.keyCode,e.charCode,e.repeat,e.isTrusted,e.composed].join(':'));
          if (e.repeat) e.preventDefault();
        })"#,
    );
    for (down, repeat) in [(true, false), (true, true), (false, false)] {
        rt.dispatch_focused_key("a", down, repeat, Default::default())
            .unwrap();
    }
    assert_eq!(
        eval(&mut rt, "log.join('|')"),
        "keydown:a:KeyA:65:0:false:true:true|keypress:a:KeyA:97:97:false:true:true|keydown:a:KeyA:65:0:true:true:true|keyup:a:KeyA:65:0:false:true:true"
    );
}

fn fixup<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(
        eval(
            &mut rt,
            "b.focus(); b.onblur=()=>c.focus(); a.focus(); document.activeElement.id"
        ),
        "c"
    );
    assert_eq!(
        eval(
            &mut rt,
            "c.disabled=true; document.activeElement===document.body"
        ),
        "true"
    );
    assert_eq!(
        eval(
            &mut rt,
            "h.tabIndex=-1; h.focus(); h.remove(); document.activeElement===document.body"
        ),
        "true"
    );
    assert_eq!(
        eval(&mut rt, "[a.tabIndex,b.tabIndex,h.tabIndex].join(',')"),
        "0,2,-1"
    );
}

fn shadow<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(
        eval(
            &mut rt,
            r#"
        var root=h.attachShadow({mode:'open',delegatesFocus:true});
        var x=document.createElement('input'); root.appendChild(x);
        h.focus(); document.activeElement===h && root.activeElement===x"#
        ),
        "true"
    );
    assert_eq!(
        eval(
            &mut rt,
            r#"
            var y = document.createElement('input'); root.appendChild(y);
            document.addEventListener('focusout',e=>log.push(e.target.id+':'+e.relatedTarget.id));
            y.focus(); a.focus(); log.join('|')"#
        ),
        "h:a"
    );
    tab(&mut rt, false);
    assert_eq!(
        eval(
            &mut rt,
            "document.activeElement===h && root.activeElement===x"
        ),
        "true"
    );
    tab(&mut rt, true);
    assert_eq!(
        eval(
            &mut rt,
            "document.activeElement===a && root.activeElement===null"
        ),
        "true"
    );
}

fn groups<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        h.innerHTML='<input type=radio id=r1 name=n><input type=radio id=r2 name=n checked><button id=end>last</button>';
        a.focus();"#,
    );
    assert!(rt.focused_node().is_some());
    tab(&mut rt, false);
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "r2");
    tab(&mut rt, false);
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "end");
    tab(&mut rt, true);
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "r2");
    eval(&mut rt, "document.activeElement.blur()");
    assert!(rt.focused_node().is_none());
}

fn autofocus_order<E: ScriptEngineLive>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.parse_document_interleaved(
        "<body><input id=first autofocus><input id=second autofocus>",
        &NoScriptLoader,
    );
    assert_eq!(
        eval(
            &mut rt,
            r#"
            var events=[], firstInput=document.getElementById("first");
            var extra=document.createElement("input");
            extra.autofocus=true;
            document.body.insertBefore(extra,firstInput);
            document.addEventListener("focusin",e=>events.push(e.target.id));
            requestAnimationFrame(()=>events.push("frame"));
            document.activeElement===document.body"#,
        ),
        "true"
    );
    assert_eq!(rt.run_animation_frame_callbacks(16.0).unwrap(), 1);
    assert_eq!(eval(&mut rt, "events.join(',')"), "first,frame");
    eval(
        &mut rt,
        r#"firstInput.blur(); document.body.appendChild(extra)"#,
    );
    assert!(!rt.has_animation_frame_callbacks().unwrap());
    rt.run_animation_frame_callbacks(32.0).unwrap();
    assert_eq!(
        eval(&mut rt, "document.activeElement===document.body"),
        "true"
    );
}

fn autofocus_reconnect<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        document.body.innerHTML='<div><input autofocus></div><input id=second autofocus>';
        var group=document.querySelector("div");
        group.remove();
        document.body.insertBefore(group,document.getElementById("second"));"#,
    );
    assert!(rt.has_animation_frame_callbacks().unwrap());
    assert_eq!(rt.run_animation_frame_callbacks(16.0).unwrap(), 0);
    assert_eq!(eval(&mut rt, "document.activeElement.id"), "second");
    assert!(!rt.has_animation_frame_callbacks().unwrap());
}

fn autofocus_eligibility<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        document.body.innerHTML='<dialog open><input autofocus></dialog><input disabled autofocus><input type=hidden autofocus>';
        "#,
    );
    rt.run_animation_frame_callbacks(16.0).unwrap();
    assert_eq!(
        eval(&mut rt, "document.activeElement===document.body"),
        "true"
    );
    assert!(!rt.has_animation_frame_callbacks().unwrap());
    eval(
        &mut rt,
        r#"
        var host=document.createElement("div");
        host.autofocus=true;
        var shadow=host.attachShadow({mode:"closed",delegatesFocus:true});
        var inner=document.createElement("input");
        shadow.appendChild(inner);
        document.body.appendChild(host);"#,
    );
    rt.run_animation_frame_callbacks(32.0).unwrap();
    assert_eq!(
        eval(
            &mut rt,
            "document.activeElement===host && shadow.activeElement===inner",
        ),
        "true"
    );
}

fn autofocus_inactive<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        var inertDoc=document.cloneNode(false);
        inertDoc.appendChild(inertDoc.createElement("html"));
        inertDoc.firstChild.innerHTML="<body><input autofocus>";
        var late=document.createElement("input");
        document.body.appendChild(late);
        late.autofocus=true;"#,
    );
    assert!(!rt.has_animation_frame_callbacks().unwrap());
    rt.run_animation_frame_callbacks(16.0).unwrap();
    assert_eq!(
        eval(
            &mut rt,
            "inertDoc.activeElement===inertDoc.body && document.activeElement===document.body",
        ),
        "true"
    );
}

fn autofocus_explicit<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(
        &mut rt,
        r#"
        var added=document.createElement("button");
        added.autofocus=true;
        document.body.appendChild(added);
        a.focus();"#,
    );
    rt.run_animation_frame_callbacks(16.0).unwrap();
    assert_eq!(eval(&mut rt, "document.activeElement===a"), "true");
}

/// What has the focus, with a `+` where a page shows it.
fn shown<E: ScriptEngineLive>(rt: &mut Runtime<E>) -> String {
    eval(
        rt,
        "(document.activeElement.id||'body')+(document.querySelector(':focus-visible')?'+':'')",
    )
}

fn named<E: ScriptEngineLive>(rt: &Runtime<E>, id: &str) -> u64 {
    let host = rt.host().borrow();
    let name = (Namespace::default(), LocalName::from("id"));
    let mut open = vec![host.dom.document()];
    loop {
        let node = open.pop().expect("a named element");
        if host.dom.attribute(node, &name.0, &name.1) == Some(id) {
            break node.raw();
        }
        open.extend(host.dom.dom_children(node));
    }
}

fn press<E: ScriptEngineLive>(rt: &mut Runtime<E>, id: &str) -> String {
    let node = named(rt, id);
    rt.dispatch_pointer_focus(node).unwrap();
    shown(rt)
}

fn cue<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(shown(&mut rt), "body");
    assert_eq!(press(&mut rt, "b"), "b");
    assert_eq!(press(&mut rt, "a"), "a+");
    assert_eq!(press(&mut rt, "c"), "c");
    let key = |rt: &mut Runtime<E>, key: &str, modifiers| {
        rt.dispatch_focused_key(key, true, false, modifiers)
            .unwrap();
        shown(rt)
    };
    let ctrl = FormKeyModifiers {
        ctrl: true,
        ..Default::default()
    };
    assert_eq!(key(&mut rt, "Control", Default::default()), "c");
    assert_eq!(key(&mut rt, "y", ctrl), "c", "a shortcut");
    eval(&mut rt, "c.onkeydown = e => e.preventDefault()");
    assert_eq!(key(&mut rt, "y", Default::default()), "c+");
    assert_eq!(press(&mut rt, "c"), "c+", "it stays where it was");
    assert_eq!(press(&mut rt, "b"), "b");

    eval(&mut rt, "h.tabIndex = -1; h.focus()");
    assert_eq!(
        shown(&mut rt),
        "h",
        "a script carries on what the press began"
    );
    eval(&mut rt, "h.focus({ focusVisible: true })");
    assert_eq!(shown(&mut rt), "h+", "also where it has the focus already");
    eval(&mut rt, "a.focus({ focusVisible: false })");
    assert_eq!(shown(&mut rt), "a");
    assert_eq!(
        eval(
            &mut rt,
            "String(a.matches(':focus') && !a.matches(':FOCUS-VISIBLE'))"
        ),
        "true"
    );
    eval(&mut rt, "a.blur()");
    assert_eq!(shown(&mut rt), "body");
    tab(&mut rt, false);
    assert_eq!(shown(&mut rt), "c+");
}

fn delegated_focus_stays_on_the_inner_control<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(
        eval(
            &mut rt,
            r#"
            var root = h.attachShadow({mode: 'open', delegatesFocus: true});
            root.innerHTML = '<input id=first><input id=second><span id=copy>plain text</span>';
            var first = root.getElementById('first'), second = root.getElementById('second');
            h.focus();
            var choseFirst = root.activeElement === first;
            second.autofocus = true;
            a.focus();
            h.focus();
            choseFirst && root.activeElement === second
        "#
        ),
        "true"
    );
    eval(
        &mut rt,
        "first.focus(); first.addEventListener('blur', () => log.push('blur')); h.focus()",
    );
    press(&mut rt, "h");
    let text = {
        let host = rt.host().borrow();
        let dom = &host.dom;
        let name = LocalName::from("id");
        let mut open = vec![dom.document()];
        loop {
            let node = open.pop().expect("shadow text");
            if dom.attribute(node, &Namespace::default(), &name) == Some("copy") {
                break dom.dom_children(node).next().unwrap().raw();
            }
            open.extend(dom.dom_children(node));
            open.extend(dom.shadow_root_of(node));
        }
    };
    rt.dispatch_pointer_focus(text).unwrap();
    assert_eq!(
        eval(&mut rt, "root.activeElement === first && log.length === 0"),
        "true"
    );
}

fn delegated_blur_only_reaches_the_shadow_tree<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(
        eval(
            &mut rt,
            r#"
            var shadow = h.attachShadow({mode: "open", delegatesFocus: true});
            shadow.innerHTML = "<input><slot></slot>";
            var light = document.createElement("input");
            h.appendChild(light);
            h.focus();
            var inside = shadow.activeElement === shadow.querySelector("input");
            h.blur();
            var cleared = document.activeElement === document.body && shadow.activeElement === null;
            light.focus();
            light.onblur = () => log.push("blur");
            h.focus();
            h.blur();
            inside && cleared && document.activeElement === light &&
                shadow.activeElement === null && log.length === 0
        "#
        ),
        "true"
    );
}

fn nested_delegation_in_a_modal<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(
        eval(
            &mut rt,
            r#"
            var modal = document.createElement('dialog');
            document.body.appendChild(modal);
            modal.append(h, l);
            var tag = 'focus-control';
            customElements.define(tag, class extends HTMLElement {
                static formAssociated = true;
            });
            var outer = document.createElement(tag);
            outer.id = 'outer';
            l.htmlFor = 'outer';
            modal.appendChild(outer);
            var root = outer.attachShadow({mode: 'open', delegatesFocus: true});
            root.appendChild(h);
            var nested = h.attachShadow({mode: 'open', delegatesFocus: true});
            nested.innerHTML = '<button id=inside autofocus>inside</button>';
            modal.showModal();
            document.activeElement === outer && root.activeElement === h &&
                nested.activeElement === nested.getElementById('inside')
        "#
        ),
        "true"
    );
    eval(&mut rt, "nested.activeElement.blur()");
    press(&mut rt, "l");
    assert_eq!(eval(&mut rt, "nested.activeElement === null"), "true");
    let label = named(&rt, "l");
    rt.dispatch_pointer_activation(label, None).unwrap();
    assert_eq!(eval(&mut rt, "nested.activeElement?.id"), "inside");
    press(&mut rt, "l");
    rt.dispatch_pointer_activation(label, None).unwrap();
    assert_eq!(eval(&mut rt, "nested.activeElement?.id"), "inside");
}

macro_rules! cases {
    ($engine:ty) => {
        #[test]
        fn focus_shows_after_keys_and_not_after_presses() {
            cue::<$engine>()
        }
        #[test]
        fn autofocus_uses_insertion_order_before_animation_callbacks() {
            autofocus_order::<$engine>()
        }
        #[test]
        fn autofocus_reinsertion_moves_subtree_to_end() {
            autofocus_reconnect::<$engine>()
        }
        #[test]
        fn autofocus_checks_current_eligibility_and_delegates() {
            autofocus_eligibility::<$engine>()
        }
        #[test]
        fn autofocus_requires_connection_to_an_active_document() {
            autofocus_inactive::<$engine>()
        }
        #[test]
        fn autofocus_never_steals_existing_focus() {
            autofocus_explicit::<$engine>()
        }
        #[test]
        fn radio_group_and_embedding_target() {
            groups::<$engine>()
        }
        #[test]
        fn trusted_tab_order_and_cancel() {
            traversal::<$engine>()
        }
        #[test]
        fn keypress_and_repeat() {
            keys::<$engine>()
        }
        #[test]
        fn removal_disable_and_reentrancy() {
            fixup::<$engine>()
        }
        #[test]
        fn delegated_focus_stays() {
            delegated_focus_stays_on_the_inner_control::<$engine>()
        }
        #[test]
        fn delegated_blur_preserves_slotted_focus() {
            delegated_blur_only_reaches_the_shadow_tree::<$engine>()
        }
        #[test]
        fn delegated_focus_through_label_and_modal() {
            nested_delegation_in_a_modal::<$engine>()
        }
        #[test]
        fn shadow_delegation() {
            shadow::<$engine>()
        }
    };
}
mod bole {
    use super::*;
    cases!(script_engine_boa::BoaEngine);
}
#[cfg(not(target_arch = "wasm32"))]
mod vano {
    use super::*;
    cases!(script_engine_nova::NovaEngine);
}
