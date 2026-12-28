//! What a page hears of a mouse, a pen or a finger. The elements lie where their `data-box` says.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use genet_scripted_dom::NodeId;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    ContextMenu, ElementMetrics, FormKeyModifiers, GeometryHandler, HostState, IntersectionReport,
    IntersectionRequest, NoScriptLoader, PointPlaces, PointerAction, PointerButton, PointerInput,
    PointerKind, PointerOutcome, PointerSettings, Runtime,
};

/// Left, top, width and height of the elements that have a `data-box`.
struct Boxes(Weak<RefCell<HostState>>);

impl Boxes {
    fn of(&self, node: NodeId) -> Option<[f32; 4]> {
        let host = self.0.upgrade()?;
        let host = host.borrow();
        if host
            .dom
            .element_name(node)
            .is_some_and(|name| &*name.local == "dialog")
            && host
                .dom
                .attribute(node, &Namespace::default(), &LocalName::from("open"))
                .is_none()
        {
            return None;
        }
        let name = LocalName::from("data-box");
        let text = host.dom.attribute(node, &Namespace::default(), &name)?;
        let numbers = text.split(' ').map(|number| number.parse().ok());
        numbers.collect::<Option<Vec<f32>>>()?.try_into().ok()
    }

    fn all(&self) -> Vec<NodeId> {
        let host = self.0.upgrade().expect("the page");
        let dom = &host.borrow().dom;
        let mut open = vec![dom.document()];
        let mut nodes = Vec::new();
        while let Some(node) = open.pop() {
            nodes.push(node);
            let children: Vec<_> = dom.dom_children(node).collect();
            open.extend(children.into_iter().rev());
        }
        nodes
    }
}

impl GeometryHandler for Boxes {
    fn element_at(&self, x: f32, y: f32) -> Option<u64> {
        let is_hit = |node: &NodeId| {
            self.of(*node).is_some_and(|[left, top, width, height]| {
                (left..left + width).contains(&x) && (top..top + height).contains(&y)
            })
        };
        self.all().into_iter().rfind(is_hit).map(NodeId::raw)
    }

    fn point_places(&self, node: u64, x: f32, y: f32) -> Option<PointPlaces> {
        let [left, top, ..] = self.of(NodeId::from_raw(node))?;
        let place = [x - left, y - top];
        Some(PointPlaces {
            in_padding_box: place,
            in_content_box: place,
            in_layer: place,
        })
    }

    fn intersection(&self, _request: &IntersectionRequest) -> Option<IntersectionReport> {
        None
    }

    fn client_rects(&self, node: u64) -> Vec<[f32; 4]> {
        self.of(NodeId::from_raw(node)).into_iter().collect()
    }

    fn metrics(&self, _node: u64) -> Option<ElementMetrics> {
        None
    }

    fn set_scroll(&self, _node: u64, _left: Option<f32>, _top: Option<f32>) {}

    fn viewport_scroll(&self) -> (f32, f32) {
        (0.0, 0.0)
    }

    fn set_viewport_scroll(&self, _x: f32, _y: f32) -> (f32, f32) {
        (0.0, 0.0)
    }
}

const HELPERS: &str = "
    var lines = [];
    function log() { lines.push([].join.call(arguments, ' ')); }
    function at(id) { return document.getElementById(id); }
    function hear(types, tell) {
        types.split(' ').forEach(function(type) {
            document.addEventListener(type, function(event) {
                var target = event.target.id || event.target.nodeName;
                log.apply(null, [type, target].concat(tell ? tell(event) : []));
            }, true);
        });
    }";

struct Page<E: ScriptEngine>(Runtime<E>);

impl<E: ScriptEngine> Page<E> {
    fn open(body: &str) -> Self {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://page.test/").expect("address");
        rt.parse_document_interleaved(
            &format!("<!DOCTYPE html><body>{body}</body>"),
            &NoScriptLoader,
        );
        rt.set_viewport_size(800.0, 600.0);
        rt.set_geometry_handler(Box::new(Boxes(Rc::downgrade(rt.host()))));
        rt.eval(HELPERS).expect("helpers");
        let mut page = Self(rt);
        page.settings(f64::INFINITY, 4.0, false);
        page
    }

    fn settings(&mut self, ms: f64, distance: f64, menu_after_release: bool) {
        self.0.set_pointer_settings(PointerSettings {
            double_click_ms: ms,
            double_click_distance: distance,
            menu_after_release,
        });
    }

    /// Runs a script and then the tasks of the page, and gives what the page logged.
    fn run(&mut self, script: &str) -> Vec<String> {
        self.0.eval(script).expect(script);
        self.0.run_event_loop(50).expect("tasks");
        let lines = self.0.eval("lines.splice(0).join('\\n')").expect("lines");
        let lines = self.0.value_to_string(&lines).expect("text");
        lines.lines().map(str::to_owned).collect()
    }

    fn mouse(&mut self, action: PointerAction, x: f64, y: f64) -> PointerOutcome {
        let input = PointerInput::mouse(action, (x, y), FormKeyModifiers::default());
        self.0.pointer_input(&input).expect("input")
    }

    fn click(&mut self, x: f64, y: f64) -> Vec<String> {
        self.mouse(PointerAction::Press(PointerButton::Primary), x, y);
        self.mouse(PointerAction::Release(PointerButton::Primary), x, y);
        self.run("")
    }
}

const PRESS: PointerAction = PointerAction::Press(PointerButton::Primary);
const RELEASE: PointerAction = PointerAction::Release(PointerButton::Primary);

fn presses_at_one_place_count_up<E: ScriptEngine>() {
    let mut page = Page::<E>::open("<p id=p data-box='0 0 100 100'></p>");
    page.run("hear('mousedown click dblclick', function(event) { return event.detail; })");
    assert_eq!(page.click(10.0, 10.0), ["mousedown p 1", "click p 1"]);
    assert_eq!(
        page.click(12.0, 14.0),
        ["mousedown p 2", "click p 2", "dblclick p 2"]
    );
    assert_eq!(page.click(12.0, 14.0), ["mousedown p 3", "click p 3"]);
    assert_eq!(page.click(20.0, 14.0), ["mousedown p 1", "click p 1"]);
    page.settings(-1.0, 4.0, false);
    assert_eq!(page.click(20.0, 14.0), ["mousedown p 1", "click p 1"]);
}

fn labels_and_image_buttons_pass_the_place_on<E: ScriptEngine>() {
    let mut page = Page::<E>::open(
        "<label id=label for=box data-box='0 0 50 50'></label><input id=box type=checkbox>
        <form id=form><input id=image name=i type=image data-box='100 20 40 40'></form>",
    );
    page.run(
        "hear('click focus change', function(event) {
            return event.type === 'click' ? [event.clientX, event.clientY, event.detail, event.pointerType] : [];
        });
        at('form').onsubmit = function(event) {
            log(Array.from(new FormData(event.target, event.submitter), String).join(' '));
            event.preventDefault();
        };",
    );
    assert_eq!(
        page.click(10.0, 12.0),
        [
            "click label 10 12 1 mouse",
            "focus box",
            "click box 10 12 1 mouse",
            "change box"
        ]
    );
    assert_eq!(
        page.click(105.0, 27.0),
        ["focus image", "click image 105 27 1 mouse", "i.x,5 i.y,7"]
    );
    assert_eq!(
        page.run("log(Array.from(new FormData(at('form'), at('image')), String).join(' '))"),
        ["i.x,5 i.y,7"]
    );
}

fn the_menu_waits_for_the_system<E: ScriptEngine>() {
    let mut page = Page::<E>::open("<p id=p data-box='0 0 100 100'></p>");
    page.run("hear('contextmenu mousedown mouseup auxclick')");
    let press = PointerAction::Press(PointerButton::Secondary);
    let release = PointerAction::Release(PointerButton::Secondary);
    assert_eq!(page.mouse(press, 5.0, 5.0).menu, ContextMenu::Wanted);
    assert_eq!(page.mouse(release, 5.0, 5.0).menu, ContextMenu::NotAsked);
    let order = ["mousedown p", "contextmenu p", "mouseup p", "auxclick p"];
    assert_eq!(page.run(""), order);
    page.settings(500.0, 4.0, true);
    page.run("document.oncontextmenu = function() { return false; }");
    assert_eq!(page.mouse(press, 5.0, 5.0).menu, ContextMenu::NotAsked);
    assert_eq!(page.mouse(release, 5.0, 5.0).menu, ContextMenu::Refused);
    let order = ["mousedown p", "mouseup p", "auxclick p", "contextmenu p"];
    assert_eq!(page.run(""), order);
}

fn one_move_stands_for_several<E: ScriptEngine>() {
    let mut page = Page::<E>::open("<p id=p data-box='0 0 100 100'></p>");
    page.mouse(PointerAction::Move, 10.0, 10.0);
    page.run(
        "document.onpointermove = function(event) {
            var parts = event.getCoalescedEvents();
            log(event.clientX, event.movementX, parts === event.getCoalescedEvents());
            parts.forEach(function(part) { log(part.type, part.clientX, part.movementX, part.isTrusted, part.target.id); });
        }",
    );
    let input = PointerInput {
        passed: vec![(11.0, 10.0), (14.0, 10.0)],
        ..PointerInput::mouse(
            PointerAction::Move,
            (15.0, 10.0),
            FormKeyModifiers::default(),
        )
    };
    page.0.pointer_input(&input).expect("input");
    let lines = page.run("");
    let parts = [
        "pointermove 11 1 true p",
        "pointermove 14 3 true p",
        "pointermove 15 1 true p",
    ];
    assert_eq!(lines[0].split(' ').take(2).collect::<Vec<_>>(), ["15", "5"]);
    assert_eq!(lines[1..], parts);

    page.0.set_secure_context(true).unwrap();
    page.run(
        "document.onpointermove = null;
         hear('pointerrawupdate pointermove', function(event) {
             return event.getCoalescedEvents().map(function(part) {
                 return part.clientX + ':' + part.movementX;
             });
         })",
    );
    page.0.pointer_input(&input).expect("out and back");
    page.mouse(PointerAction::Move, 15.0, 10.0);
    page.mouse(PointerAction::Move, 18.0, 10.0);
    assert_eq!(
        page.run(""),
        [
            "pointerrawupdate p 11:-4 14:3 15:1",
            "pointermove p 11:-4 14:3 15:1",
            "pointerrawupdate p 18:3",
            "pointermove p 18:3",
        ]
    );
}

fn links_are_left_to_the_host<E: ScriptEngine>() {
    let mut page = Page::<E>::open("<a id=a href=there data-box='0 0 100 100'>there</a>");
    page.run("hear('click')");
    page.mouse(PRESS, 5.0, 5.0);
    let click = page.mouse(RELEASE, 5.0, 5.0).click.expect("a click");
    assert_eq!(click.link.as_deref(), Some("https://page.test/there"));
    page.mouse(PRESS, 5.0, 5.0);
    let input = PointerInput::mouse(RELEASE, (50.0, 5.0), FormKeyModifiers::default());
    let dragged = PointerInput {
        was_drag: true,
        ..input
    };
    let outcome = page.0.pointer_input(&dragged).expect("input");
    assert_eq!(outcome.click.expect("a click").link, None);
    page.0
        .eval("document.onclick = function() { return false; }")
        .expect("cancel the next click");
    page.mouse(PRESS, 5.0, 5.0);
    let click = page.mouse(RELEASE, 5.0, 5.0).click.expect("a click");
    assert_eq!((click.link, click.is_cancelled), (None, true));
    assert_eq!(page.run(""), ["click a"; 3]);
    page.run("document.onclick = null; document.head.innerHTML = '<base href=/new/>'");
    page.mouse(PRESS, 5.0, 5.0);
    let click = page.mouse(RELEASE, 5.0, 5.0).click.expect("a click");
    assert_eq!(click.link.as_deref(), Some("https://page.test/new/there"));
}

const POINTER_EVENTS: &str = "pointerover pointerenter pointerdown gotpointercapture pointermove
    pointerup pointercancel lostpointercapture pointerout pointerleave";

fn a_finger_holds_what_it_touched<E: ScriptEngine>() {
    let body = "<p id=a data-box='0 0 50 50'></p><p id=b data-box='50 0 50 50'></p>";
    let mut page = Page::<E>::open(body);
    page.run(&format!(
        "hear(`{POINTER_EVENTS}`.split(/\\s+/).join(' '), function(event) {{
            return [event.pointerType, event.isPrimary, event.pressure];
        }})"
    ));
    let mut touch = |action, x| {
        let input = PointerInput {
            kind: PointerKind::Touch,
            ..PointerInput::mouse(action, (x, 5.0), FormKeyModifiers::default())
        };
        page.0.pointer_input(&input).expect("input")
    };
    touch(PRESS, 5.0);
    touch(PointerAction::Move, 60.0);
    touch(RELEASE, 60.0);
    let lines = page.run("");
    let expected = [
        "pointerover a touch true 0.5",
        "pointerenter HTML touch true 0.5",
        "pointerenter BODY touch true 0.5",
        "pointerenter a touch true 0.5",
        "pointerdown a touch true 0.5",
        "gotpointercapture a touch true 0.5",
        "pointermove a touch true 0.5",
        "pointerup a touch true 0",
        "lostpointercapture a touch true 0",
        "pointerout a touch true 0",
        "pointerleave a touch true 0",
        "pointerleave BODY touch true 0",
        "pointerleave HTML touch true 0",
    ];
    let of_elements = |line: &&String| !line.contains("#document");
    assert_eq!(
        lines.iter().filter(of_elements).collect::<Vec<_>>(),
        expected
    );
}

fn the_system_takes_a_pointer_away<E: ScriptEngine>() {
    let mut page = Page::<E>::open("<p id=p data-box='0 0 100 100'></p>");
    page.run(
        "hear('pointercancel pointerout mouseout pointerup mouseup click', function(event) {
            return [event.relatedTarget, event.buttons];
        });
        onmouseup = function(event) { log('window', event.type, event.target === window); };",
    );
    page.mouse(PRESS, 5.0, 5.0);
    let outcome = page.mouse(PointerAction::Cancel, 5.0, 5.0);
    assert!(!outcome.is_held);
    assert_eq!(
        page.run(""),
        [
            "pointercancel p  0",
            "pointerout p  0",
            "window mouseup true"
        ]
    );
    assert!(page.mouse(RELEASE, 5.0, 5.0).click.is_none());
    page.mouse(PointerAction::Move, 6.0, 5.0);
    page.mouse(PointerAction::Leave, 6.0, 5.0);
    let lines = page.run("");
    assert_eq!(lines, ["pointerout p  0", "mouseout p  0"]);
}

fn only_an_active_pointer_can_be_captured<E: ScriptEngine>() {
    let mut page = Page::<E>::open("<p id=p data-box='0 0 100 100'></p>");
    page.run(
        "function ask(element, id) {
            try { element.setPointerCapture(id); } catch (error) { return error.name; }
            return element.hasPointerCapture(id);
        }
        document.onpointerdown = function(event) {
            var loose = document.createElement('p');
            log(ask(event.target, 9), ask(loose, event.pointerId), ask(event.target, event.pointerId));
            event.target.releasePointerCapture(event.pointerId);
            log(event.target.hasPointerCapture(event.pointerId));
        };",
    );
    page.mouse(PointerAction::Move, 5.0, 5.0);
    assert_eq!(
        page.run("log(ask(at('p'), 1), ask(at('p'), 2))"),
        ["false NotFoundError"]
    );
    page.mouse(PRESS, 5.0, 5.0);
    assert_eq!(
        page.run(""),
        ["NotFoundError InvalidStateError true", "false"]
    );
}

fn a_held_press_does_not_follow_a_removed_target<E: ScriptEngine>() {
    for replace in [
        "at('outer').textContent = 'changed'",
        "at('outer').innerHTML = '<span>changed</span>'",
        "at('frame').contentDocument.body.append(at('inside'))",
    ] {
        let mut page = Page::<E>::open(
            "<div id=outer data-box='0 0 80 80'><div id=inside data-box='0 0 40 40'></div></div>
             <iframe id=frame></iframe>",
        );
        page.run("hear('pointerdown pointerup click')");
        page.mouse(PRESS, 10.0, 10.0);
        assert_eq!(page.run(replace), ["pointerdown inside"]);
        page.0.collect_garbage();
        page.mouse(RELEASE, 10.0, 10.0);
        assert_eq!(page.run(""), ["pointerup outer"], "{replace}");
        assert_eq!(
            page.click(10.0, 10.0),
            ["pointerdown outer", "pointerup outer", "click outer"]
        );
    }
}

fn presses_close_open_layers<E: ScriptEngine>() {
    let mut page = Page::<E>::open(
        "<p id=p data-box='0 0 300 300'></p><div id=popover popover data-box='0 0 50 50'></div>
        <dialog id=dialog closedby=any data-box='0 0 50 50'></dialog>",
    );
    page.run(
        "function show() { log(at('popover').matches(':popover-open'), at('dialog').open); }
        document.addEventListener('pointerdown', show);
        document.addEventListener('pointerup', show);
        at('popover').showPopover();",
    );
    page.click(5.0, 5.0);
    assert_eq!(page.run("lines = []; show()"), ["true false"]);
    assert_eq!(
        page.click(90.0, 5.0),
        ["true false", "false false"],
        "it closes before the page hears of the release"
    );
}

macro_rules! on_both_engines {
    ($($name:ident),+ $(,)?) => {
        mod boa {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_boa::BoaEngine>();
            })+
        }

        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_nova::NovaEngine>();
            })+
        }
    };
}

on_both_engines!(
    presses_at_one_place_count_up,
    labels_and_image_buttons_pass_the_place_on,
    the_menu_waits_for_the_system,
    one_move_stands_for_several,
    links_are_left_to_the_host,
    a_finger_holds_what_it_touched,
    the_system_takes_a_pointer_away,
    only_an_active_pointer_can_be_captured,
    presses_close_open_layers,
    a_held_press_does_not_follow_a_removed_target,
);
