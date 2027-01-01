#![cfg(feature = "livery")]

use genet_document_resources::ResourceResponseSnapshot;
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

fn open<E: ScriptEngine>(html: &str) -> LiveryScriptedDocument<E> {
    let mut doc = LiveryScriptedDocument::<E>::from_body_with_options(
        html,
        ResourceResponseSnapshot::default(),
        "https://example.test/page",
        ScriptedDocumentOptions::default(),
    )
    .unwrap();
    for time in [16.0, 32.0, 48.0] {
        doc.frame(800, 600);
        doc.pump(time);
    }
    doc
}

fn window_focus<E: ScriptEngine>() {
    let mut doc = open::<E>(
        r#"<!doctype html><iframe style="margin:60px" srcdoc="<input id=field>"></iframe>"#,
    );
    doc.evaluate(
        r#"
        var log=[], child=frames[0], field=child.document.querySelector('input');
        field.focus();
        for (let type of ['blur','focus','focusin','focusout','change','keydown']) {
            field.addEventListener(type,e=>log.push(type));
        }
        for (let type of ['blur','focus']) child.addEventListener(type,e=>log.push(type+' window'));
        function state() {
            return [document.hasFocus(), child.document.hasFocus(), child.document.activeElement.id,
                    field.value, log.splice(0).join('/')].join(' ');
        }
    "#,
    )
    .unwrap();
    assert!(doc.host_editable_focus());
    doc.frame(800, 600);
    let caret = doc.host_text_input_state().unwrap().caret;
    assert!(caret.x >= 60.0 && caret.y >= 60.0, "{caret:?}");
    assert!(doc.host_text_input("insert", "x", "insertText"));
    doc.set_window_focus(false);
    doc.set_window_focus(false);
    assert!(!doc.host_editable_focus());
    assert!(!doc.dispatch_host_key("x", true, false, false, false, false, false));
    assert!(!doc.host_text_input("insert", "y", "insertText"));
    assert!(!doc.move_host_focus(false));
    assert_eq!(
        doc.evaluate_to_string("state()").unwrap(),
        "false false field x change/blur/focusout/blur window"
    );
    doc.set_window_focus(true);
    doc.set_window_focus(true);
    assert!(doc.host_editable_focus());
    assert_eq!(
        doc.evaluate_to_string("state()").unwrap(),
        "true true field x focus window/focus/focusin"
    );
}

fn overtaken_focus<E: ScriptEngine>() {
    let mut doc =
        open::<E>(r#"<!doctype html><input><button></button><iframe srcdoc="<input>"></iframe>"#);
    assert_eq!(
        doc.evaluate_to_string(
            r#"
        var target = document.querySelector('button'), source = document.querySelector('input'),
            child = frames[0].document, inner = child.querySelector('input'), log = [];
        source.focus();
        source.onblur = () => inner.focus();
        target.onfocus = () => log.push('wrong');
        inner.onfocus = () => log.push('inner');
        target.focus();
        [document.activeElement.localName, child.activeElement.localName, log.join('/')].join(' ')
    "#
        )
        .unwrap(),
        "iframe input inner"
    );
}

fn fragment<E: ScriptEngine>() {
    let mut doc = open::<E>(
        r#"<!doctype html><input id=before><div id=skip>here</div>
        <input id=after><iframe srcdoc="<button>child</button>"></iframe>"#,
    );
    doc.scroll_to_fragment("skip");
    assert!(doc.move_focus(false, false));
    assert_eq!(
        doc.evaluate_to_string("document.activeElement.id").unwrap(),
        "after"
    );
    assert!(doc.move_focus(false, false));
    assert_eq!(doc.evaluate_to_string(
        "[document.activeElement.localName,document.activeElement.matches(':focus'),frames[0].document.activeElement.localName].join()"
    ).unwrap(), "iframe,false,button");
}

const SCROLLERS: &str = r#"<!doctype html>
    <style>body{margin:0} #box{width:200px;height:100px;overflow:auto}
    #hit{width:400px;height:300px} #tail{height:1500px}</style>
    <div id=box><div id=hit></div></div><div id=tail></div>"#;

fn wheel<E: ScriptEngine>() {
    let mut doc = open::<E>(SCROLLERS);
    doc.evaluate(r#"
        var log=[], box=document.querySelector('#box'), stopWheel=true;
        addEventListener('wheel', e => {
            log.push([e.type,e.target.id,e.clientX,e.clientY,e.deltaX,e.deltaY,e.deltaMode,
                      e.isTrusted,e.bubbles,e.composed,e.cancelable,e instanceof WheelEvent].join(':'));
            if (stopWheel) e.preventDefault();
        }, {passive:false});
        addEventListener('mousewheel', () => log.push('duplicate'));
        function pos() { return [box.scrollLeft,box.scrollTop,scrollY].join() }
    "#).unwrap();
    assert!(doc.scroll_at(30.0, 15.0, 12.0, 40.0));
    assert_eq!(doc.evaluate_to_string("pos()").unwrap(), "0,0,0");
    assert_eq!(
        doc.evaluate_to_string("log.join('/')").unwrap(),
        "wheel:hit:30:15:12:40:0:true:true:true:true:true"
    );
    doc.evaluate("stopWheel=false").unwrap();
    assert!(doc.scroll_at(30.0, 15.0, 12.0, 40.0));
    assert_eq!(doc.evaluate_to_string("pos()").unwrap(), "12,40,0");
    assert!(doc.scroll_at(30.0, 15.0, 0.0, 1000.0));
    assert_eq!(doc.evaluate_to_string("pos()").unwrap(), "12,200,0");
    assert!(doc.scroll_at(30.0, 15.0, 0.0, 10.0));
    assert_eq!(doc.evaluate_to_string("pos()").unwrap(), "12,200,10");
    assert_eq!(doc.evaluate_to_string("String(log.length)").unwrap(), "4");
}

fn wheel_frames<E: ScriptEngine>() {
    let mut doc = open::<E>(
        r#"<!doctype html>
        <style>body{margin:0;height:1600px}iframe{border:0;margin:10px}</style>
        <iframe width=300 height=150 srcdoc="<!doctype html><body style='margin:0;height:450px'>
            <div style='height:80px;overflow:auto'><p style='margin:0;height:200px'></p></div>
        "></iframe>"#,
    );
    doc.evaluate(r#"
        var log=[], child=frames[0], inner=child.document.querySelector('div');
        child.addEventListener('wheel',e=>log.push([e.target.localName,e.clientX,e.clientY].join()));
        addEventListener('wheel',()=>log.push('outside'));
        child.addEventListener('scroll',()=>log.push('child'));
        inner.addEventListener('scroll',()=>log.push('inner'));
        addEventListener('scroll',()=>log.push('outer'));
        function pos() { return [inner.scrollTop,child.scrollY,scrollY].join() }
    "#).unwrap();
    for expected in ["120,0,0", "120,300,0", "120,300,1000"] {
        assert!(doc.scroll_at(40.0, 25.0, 0.0, 1000.0));
        assert_eq!(doc.evaluate_to_string("pos()").unwrap(), expected);
    }
    doc.frame(800, 600);
    doc.pump(64.0);
    assert_eq!(
        doc.evaluate_to_string("log.join('/')").unwrap(),
        "p,30,15/p,30,15/body,30,15/outer/inner/child"
    );
    doc.evaluate("child.focus()").unwrap();
    assert!(doc.scroll_for_key(genet_scripted::ScrollKey::Home));
    assert_eq!(doc.evaluate_to_string("pos()").unwrap(), "120,0,1000");
    assert!(doc.scroll_for_key(genet_scripted::ScrollKey::Home));
    assert_eq!(doc.evaluate_to_string("pos()").unwrap(), "120,0,0");
}

fn view_events<E: ScriptEngine>() {
    let mut doc = open::<E>(SCROLLERS);
    doc.evaluate(r#"
        var log=[], box=document.querySelector('#box');
        addEventListener('resize',e=>log.push('resize:'+ (e.target===window)));
        for (let type of ['scroll','scrollend']) {
            box.addEventListener(type,e=>log.push(type+':box:'+e.bubbles));
            document.addEventListener(type,e=>log.push(type+':'+(e.target===document)+':'+e.bubbles));
            addEventListener(type,e=>log.push(type+':window'));
        }
        function take() { return log.splice(0).join('/') }
        box.scrollTop=12; box.scrollTo(0,15); box.scrollBy(0,5);
        scrollTo(0,15); scrollTo(0,25);
        requestAnimationFrame(()=>log.push('frame'));
    "#).unwrap();
    doc.frame(820, 600);
    doc.frame(840, 600);
    assert_eq!(doc.evaluate_to_string("take()").unwrap(), "");
    doc.pump(64.0);
    assert_eq!(
        doc.evaluate_to_string("take()").unwrap(),
        "resize:true/scroll:box:false/scroll:true:true/scroll:window/scrollend:box:false/scrollend:true:true/scrollend:window/frame"
    );
    doc.evaluate("box.scrollTop=20; scrollTo(0,25)").unwrap();
    doc.pump(80.0);
    assert_eq!(doc.evaluate_to_string("take()").unwrap(), "");
    doc.evaluate(
        r#"
        box.addEventListener('scroll',()=>scrollTo(0,30),{once:true});
        box.scrollTop=40; box.scrollTop=20;
    "#,
    )
    .unwrap();
    assert_eq!(doc.next_wake_delay(), Some(0.0));
    doc.pump(96.0);
    assert_eq!(
        doc.evaluate_to_string("take()").unwrap(),
        "scroll:box:false/scrollend:box:false"
    );
    assert_eq!(doc.next_wake_delay(), Some(0.0));
    doc.pump(112.0);
    assert_eq!(
        doc.evaluate_to_string("take()").unwrap(),
        "scroll:true:true/scroll:window/scrollend:true:true/scrollend:window"
    );
}

fn fallback<E: ScriptEngine>() {
    let mut doc = open::<E>(SCROLLERS);
    doc.evaluate(
        r#"
        var log=[], saved, hit=document.querySelector('#hit'), box=document.querySelector('#box');
        hit.addEventListener('mousewheel', e => {
            saved=e;
            log.push(e.type+':'+e.isTrusted+':'+e.cancelable);
            e.preventDefault();
        }, {passive:false});
        box.addEventListener('wheel',e=>log.push(e.type+':'+(e===saved)+':'+e.defaultPrevented));
        box.addEventListener('mousewheel',()=>log.push('duplicate'));
        hit.dispatchEvent(new WheelEvent('wheel', {bubbles:true}));
    "#,
    )
    .unwrap();
    assert_eq!(
        doc.evaluate_to_string("log.splice(0).join('/')").unwrap(),
        "wheel:false:false"
    );
    assert!(doc.scroll_at(15.0, 15.0, 0.0, 30.0));
    assert_eq!(
        doc.evaluate_to_string("log.concat(saved.type,box.scrollTop).join('/')")
            .unwrap(),
        "mousewheel:true:true/wheel:true:true/wheel/0"
    );
}

fn changed_listeners<E: ScriptEngine>() {
    let mut doc = open::<E>(SCROLLERS);
    doc.evaluate(
        r#"
        var log=[], hit=document.querySelector('#hit'), box=document.querySelector('#box');
        function modern() { log.push('removed') }
        box.addEventListener('wheel', modern, { passive:true });
        box.addEventListener('mousewheel', e => {
            e.preventDefault();
            log.push([e.type,e.cancelable,e.defaultPrevented].join(':'));
        }, { passive:false });
        hit.addEventListener('wheel', () => box.removeEventListener('wheel', modern),
            { once:true, passive:true });
    "#,
    )
    .unwrap();
    for _ in 0..2 {
        assert!(doc.scroll_at(15.0, 15.0, 0.0, 5.0));
    }
    assert_eq!(
        doc.evaluate_to_string("log.concat(box.scrollTop).join('/')")
            .unwrap(),
        "mousewheel:false:false/mousewheel:true:true/5"
    );
}

fn hidden_axis<E: ScriptEngine>() {
    let mut doc = open::<E>(&SCROLLERS.replace("overflow:auto", "overflow:hidden auto"));
    doc.evaluate("var box=document.querySelector('#box'); box.scrollLeft=20")
        .unwrap();
    assert!(doc.scroll_at(15.0, 15.0, 40.0, 30.0));
    assert_eq!(
        doc.evaluate_to_string("[box.scrollLeft,box.scrollTop,scrollY].join()")
            .unwrap(),
        "20,30,0"
    );
}

fn zero_boxes<E: ScriptEngine>() {
    let mut doc = open::<E>(
        r#"<!doctype html><style>
        #zero {width:0;height:0} .gone {display:none} .invisible {visibility:hidden}
        </style><div class=gone><input></div><input class=invisible>
        <div id=zero tabindex=0></div><object id=obj type=text/html></object>
        <video id=vid controls></video><button id=last>done</button>"#,
    );
    for expected in ["zero", "obj", "vid", "last"] {
        assert!(doc.move_focus(false, false));
        assert_eq!(
            doc.evaluate_to_string("document.activeElement.id").unwrap(),
            expected
        );
    }
}

fn retired_scroller<E: ScriptEngine>() {
    let mut doc = open::<E>(SCROLLERS);
    doc.evaluate(
        r#"
        var box = document.querySelector('#box'), log = [];
        box.addEventListener('scroll', () => log.push('stale'));
        box.addEventListener('scrollend', () => log.push('stale end'));
        addEventListener('resize', () => { log.push('resize'); box.remove(); });
        box.scrollTop=40;
    "#,
    )
    .unwrap();
    doc.frame(820, 600);
    doc.pump(64.0);
    assert_eq!(doc.evaluate_to_string("log.join()").unwrap(), "resize");
}

macro_rules! cases {
    ($engine:ty) => {
        #[test]
        fn trusted_wheel_uses_one_event_and_a_per_target_legacy_name() {
            super::fallback::<$engine>();
        }
        #[test]
        fn wheel_checks_the_listeners_again_at_each_target() {
            super::changed_listeners::<$engine>();
        }
        #[test]
        fn wheel_preserves_the_script_offset_on_a_hidden_axis() {
            super::hidden_axis::<$engine>();
        }
        #[test]
        fn tab_reaches_rendered_zero_size_boxes_but_not_hidden_fields() {
            super::zero_boxes::<$engine>();
        }
        #[test]
        fn fragment_starts_tab_and_only_the_child_matches_focus() {
            super::fragment::<$engine>();
        }
        #[test]
        fn resize_can_retire_a_pending_scroll_target() {
            super::retired_scroller::<$engine>();
        }
        #[test]
        fn one_wheel_is_cancelable_and_scrolls_the_nearest_box_with_room() {
            super::wheel::<$engine>();
        }
        #[test]
        fn wheel_chains_through_the_frame_without_redispatch() {
            super::wheel_frames::<$engine>();
        }
        #[test]
        fn view_events_are_coalesced_before_the_animation_frame() {
            super::view_events::<$engine>();
        }
        #[test]
        fn host_window_focus_keeps_the_child_field() {
            super::window_focus::<$engine>();
        }
        #[test]
        fn nested_focus_overtakes_a_change_in_another_document() {
            super::overtaken_focus::<$engine>();
        }
    };
}

mod boa {
    cases!(script_engine_boa::BoaEngine);
}

#[cfg(all(genet_vano, target_pointer_width = "64"))]
mod vano {
    cases!(script_engine_nova::NovaEngine);
}
