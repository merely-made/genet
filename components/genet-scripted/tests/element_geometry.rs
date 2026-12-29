use genet_livery::Device;
use genet_scripted::LiveryCssom;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const CSS: &str = "body { margin: 0; } \
    #box { width: 100px; height: 50px; margin-left: 20px; margin-top: 10px; } \
    #scroller { overflow: hidden; width: 100px; height: 100px; border: 5px solid black; \
                padding: 3px; margin-left: 20px; } \
    #tall { height: 300px; width: 80px; } \
    #gone { display: none; } \
    #filler { height: 1000px; }";

const HTML: &str = "<!DOCTYPE html><html><body>\
    <div id='box'></div>\
    <div id='scroller'><div id='tall'></div></div>\
    <div id='gone'></div>\
    <div id='filler'></div></body></html>";

fn setup<E: ScriptEngine>() -> (Runtime<E>, LiveryCssom) {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(HTML));
    let cssom = LiveryCssom::install(&mut runtime, &[CSS], Device::screen(400.0, 300.0));
    cssom.frame(&mut runtime, 400, 300).expect("first frame");
    runtime.set_viewport_size(400.0, 300.0);
    (runtime, cssom)
}

fn find_by_id(
    dom: &genet_scripted_dom::ScriptedDom,
    from: genet_scripted_dom::NodeId,
    id: &str,
) -> Option<genet_scripted_dom::NodeId> {
    if dom.attribute(from, &Namespace::default(), &LocalName::from("id")) == Some(id) {
        return Some(from);
    }
    dom.dom_children(from)
        .find_map(|child| find_by_id(dom, child, id))
}

fn run<E: ScriptEngine>(runtime: &mut Runtime<E>, source: &str) -> Vec<String> {
    runtime.host().borrow_mut().console.clear();
    runtime.eval(source).expect("script");
    runtime.host().borrow().console.clone()
}

fn boxes_answer_from_the_retained_frame<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(
        &mut runtime,
        "var r = document.getElementById('box').getBoundingClientRect(); \
         console.log([r.x, r.y, r.width, r.height].join()); \
         var b = document.getElementById('box'); \
         console.log([b.offsetLeft, b.offsetTop, b.offsetWidth, b.offsetHeight, \
                      b.offsetParent === document.body, b.clientWidth].join()); \
         var g = document.getElementById('gone'); \
         console.log([g.getClientRects().length, g.getBoundingClientRect().width, \
                      g.offsetParent, g.offsetWidth].join());",
    );
    assert_eq!(out[0], "20,10,100,50");
    assert_eq!(out[1], "20,10,100,50,true,100");
    assert_eq!(out[2], "0,0,,0", "no box: empty rects, zero width, null offsetParent");
}

fn geometry_follows_script_mutation_without_a_frame<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(
        &mut runtime,
        "var b = document.getElementById('box'); \
         b.style.width = '160px'; \
         console.log(b.getBoundingClientRect().width + ',' + b.offsetWidth);",
    );
    assert_eq!(out[0], "160,160");
}

fn document_point_queries_follow_script_mutation_without_a_frame<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(&mut runtime, r#"
        var button = document.createElement('button');
        button.style.cssText = 'position:absolute;left:10px;top:20px;width:80px;height:30px';
        document.body.appendChild(button);
        console.log(document.elementFromPoint(50, 35) === button);
        button.style.left = '110px';
        var hits = document.elementsFromPoint(150, 35);
        console.log([hits[0] === button, hits[hits.length-1] === document.documentElement,
                     document.elementFromPoint(50, 35) !== button].join());
        button.remove();
        console.log(document.elementsFromPoint(150, 35).indexOf(button));
        console.log([document.elementFromPoint(-1, 35) === null,
                     document.elementsFromPoint(401, 35).length].join());
    "#);
    assert_eq!(out, ["true", "true,true,true", "-1", "true,0"]);
}

fn document_point_queries_use_the_receivers_viewport<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(&mut runtime, r#"
        var frame = document.createElement('iframe');
        frame.style.cssText = 'position:absolute;left:180px;top:0;width:120px;height:80px';
        document.body.appendChild(frame);
        var child = frame.contentDocument;
        var inside = child.createElement('div');
        inside.style.cssText = 'position:absolute;left:0;top:0;width:100px;height:60px';
        child.body.appendChild(inside);
        var parentTarget = document.getElementById('box');
        console.log(Document.prototype.elementFromPoint.call(child, 40, 30) === inside);
        console.log(frame.contentWindow.Document.prototype.elementsFromPoint.call(document, 40, 30)[0] === parentTarget);
        var detached = document.implementation.createHTMLDocument('');
        console.log([detached.elementFromPoint(40, 30) === null,
                     detached.elementsFromPoint(40, 30).length].join());
    "#);
    assert_eq!(out, ["true", "true", "true,0"]);
}

fn input_image_dimensions_follow_content_box<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(&mut runtime, r#"
      var image = document.createElement('input'); image.type = 'image';
      image.width = 30; image.height = 20;
      image.style.cssText = 'display:block; width:80px; height:40px; padding:5px; border:3px solid';
      document.body.appendChild(image);
      console.log(image.width + ',' + (image.height === image.offsetHeight - 16));
      image.style.width = '90px'; console.log(image.width);
      image.style.display = 'none'; console.log(image.width + ',' + image.height);
      image.type = 'text'; console.log(image.width + ',' + image.height);
    "#);
    assert_eq!(out, vec!["80,true", "90", "30,20", "0,0"]);
}

#[test]
fn input_image_dimensions_follow_content_box_on_boa() {
    input_image_dimensions_follow_content_box::<script_engine_boa::BoaEngine>();
}

#[cfg(all(not(target_arch = "wasm32"), genet_vano))]
#[test]
fn input_image_dimensions_follow_content_box_on_nova() {
    input_image_dimensions_follow_content_box::<script_engine_nova::NovaEngine>();
}

fn scroll_containers_report_client_and_scroll_boxes<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(
        &mut runtime,
        "var s = document.getElementById('scroller'); \
         console.log([s.clientTop, s.clientLeft, s.clientWidth, s.clientHeight, \
                      s.scrollWidth, s.scrollHeight, s.scrollTop, s.scrollLeft].join());",
    );
    assert_eq!(out[0], "5,5,106,106,106,306,0,0");
}

fn element_scroll_clamps_moves_boxes_and_reads_back<E: ScriptEngine>() {
    let (mut runtime, _cssom) = setup::<E>();
    let out = run(
        &mut runtime,
        "var s = document.getElementById('scroller'), t = document.getElementById('tall'); \
         var before = t.getBoundingClientRect().y; \
         s.scrollTop = 40; \
         console.log(s.scrollTop + ',' + (before - t.getBoundingClientRect().y)); \
         s.scrollTop = 99999; \
         console.log(s.scrollTop); \
         s.scrollTo(0, 10); s.scrollBy(0, 5); \
         console.log(s.scrollTop); \
         s.scrollTo({ top: 7 }); \
         console.log(s.scrollTop + ',' + s.scrollLeft); \
         t.scrollTop = 5; console.log(t.scrollTop); \
         s.style.overflow = 'scroll clip'; \
         console.log(s.scrollTop + ',' + s.scrollHeight);",
    );
    assert_eq!(out, vec!["40,40", "200", "15", "7,0", "0", "0,306"]);
}

fn scrolled_container_reaches_paint_and_hit_test<E: ScriptEngine>() {
    let (mut runtime, cssom) = setup::<E>();
    let hit_id = |runtime: &Runtime<E>| {
        let node = cssom.hit_test(runtime, 30.0, 170.0)?;
        let host = runtime.host().borrow();
        host.dom
            .attribute(node, &Namespace::default(), &LocalName::from("id"))
            .map(str::to_owned)
    };
    assert_eq!(hit_id(&runtime).as_deref(), Some("tall"));
    run(
        &mut runtime,
        "document.getElementById('scroller').scrollTop = 200;",
    );
    cssom.frame(&mut runtime, 400, 300).expect("scrolled frame");
    assert_eq!(hit_id(&runtime).as_deref(), Some("scroller"));
    let tall = {
        let host = runtime.host().borrow();
        find_by_id(&host.dom, host.dom.document(), "tall").expect("tall element")
    };
    let rect = cssom.fragment_rect(tall).expect("fragment");
    assert_eq!(rect[1], 68.0 - 200.0, "queries subtract the scroll above");
}

fn viewport_scrolling_reaches_livery<E: ScriptEngine>() {
    let (mut runtime, cssom) = setup::<E>();
    let out = run(
        &mut runtime,
        "window.scrollTo(0, 200); \
         console.log(window.scrollY + ',' + document.documentElement.scrollTop); \
         window.scrollBy(0, 20); \
         console.log(window.scrollY); \
         window.scrollTo(0, 99999); \
         console.log(window.scrollY); \
         document.documentElement.scrollTop = 0; \
         console.log(window.scrollY); \
         console.log(document.scrollingElement === document.documentElement); \
         console.log(document.documentElement.clientHeight + ',' + document.documentElement.clientWidth);",
    );
    assert_eq!(out[0], "200,200");
    assert_eq!(out[1], "220");
    let max: f32 = out[2].parse().expect("number");
    assert!(max > 800.0 && max < 1200.0, "clamped to the content: {max}");
    assert_eq!(out[3], "0");
    assert_eq!(out[4], "true");
    assert_eq!(out[5], "300,400");
    assert_eq!(cssom.scroll(), (0.0, 0.0));
}

macro_rules! both_engines {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[test]
            fn boa() {
                super::$name::<script_engine_boa::BoaEngine>();
            }
            #[cfg(genet_vano)]
            #[test]
            fn nova() {
                super::$name::<script_engine_nova::NovaEngine>();
            }
        }
    };
}

both_engines!(boxes_answer_from_the_retained_frame);
both_engines!(geometry_follows_script_mutation_without_a_frame);
both_engines!(document_point_queries_follow_script_mutation_without_a_frame);
both_engines!(document_point_queries_use_the_receivers_viewport);
both_engines!(scroll_containers_report_client_and_scroll_boxes);
both_engines!(element_scroll_clamps_moves_boxes_and_reads_back);
both_engines!(scrolled_container_reaches_paint_and_hit_test);
both_engines!(viewport_scrolling_reaches_livery);

fn inline_boxes_follow_their_text_across_lines<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(
        "<!DOCTYPE html><html><body><div id=c style='width:60px'>\
         <span id=s>aaa bbb ccc ddd</span></div></body></html>",
    ));
    let cssom = LiveryCssom::install(&mut runtime, &["body{margin:0}"], Device::screen(300.0, 300.0));
    cssom.frame(&mut runtime, 300, 300).expect("frame");
    let out = run(
        &mut runtime,
        "var s = document.getElementById('s'); \
         var rects = s.getClientRects(), box = s.getBoundingClientRect(); \
         console.log([rects.length > 1, box.height > rects[0].height, \
                      s.offsetHeight === Math.round(box.height), s.offsetTop === 0].join());",
    );
    assert_eq!(out[0], "true,true,true,true");
}

both_engines!(inline_boxes_follow_their_text_across_lines);

fn a_range_answers_from_the_page_as_it_is_now<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(
        "<!DOCTYPE html><html><body><div id=c>abc</div></body></html>",
    ));
    let _cssom = LiveryCssom::install(
        &mut runtime,
        &["body{margin:0}"],
        Device::screen(300.0, 300.0),
    );
    let out = run(
        &mut runtime,
        "var c = document.getElementById('c'), range = document.createRange(); \
         range.selectNodeContents(c); \
         var first = range.getBoundingClientRect(); \
         console.log([first.x === 0, first.width > 0].join()); \
         c.style.marginLeft = '40px'; \
         var moved = range.getBoundingClientRect(); \
         console.log([moved.x, moved.width === first.width].join());",
    );
    assert_eq!(out, ["true,true", "40,true"]);
}

both_engines!(a_range_answers_from_the_page_as_it_is_now);

fn a_range_selects_outer_element_boxes_and_whole_text_units<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(
        "<!DOCTYPE html><div id=group><div style='display:contents'>\
         <div id=box style='width:20px;height:30px'></div></div></div>\
         <div id=text>🌠a🌠</div><div id=changed>A    ß Z</div>",
    ));
    let _cssom = LiveryCssom::install(
        &mut runtime,
        &["body { margin:0 } #changed { text-transform:uppercase; transform: translateX(45px) }"],
        Device::screen(300.0, 300.0),
    );
    let out = run(
        &mut runtime,
        r#"
        const range = document.createRange();
        const group = document.getElementById('group');
        range.selectNodeContents(group);
        const box = range.getBoundingClientRect();
        console.log([box.width, box.height].join());
        const text = document.getElementById('text').firstChild;
        range.setStart(text, 0); range.setEnd(text, 5);
        const all = range.getClientRects()[0];
        range.setStart(text, 1); range.setEnd(text, 4);
        const pairs = range.getClientRects()[0];
        console.log([pairs.x === all.x, pairs.width === all.width].join());
        range.setStart(text, 2); range.setEnd(text, 2);
        const caret = range.getClientRects()[0];
        console.log([caret.width, caret.height > 0].join());
        const changed = document.getElementById('changed').firstChild;
        range.setStart(changed, 5); range.setEnd(changed, 6);
        const expansion = range.getBoundingClientRect();
        range.setStart(changed, 6); range.setEnd(changed, 6);
        console.log([expansion.x >= 45, expansion.width > 0,
            Math.abs(range.getBoundingClientRect().left - expansion.right) < 0.01].join());
        const detached = document.createElement('div');
        detached.textContent = 'outside';
        range.selectNodeContents(detached);
        console.log(range.getClientRects().length);
    "#,
    );
    assert_eq!(out, ["20,30", "true,true", "0,true", "true,true,true", "0"]);
}

both_engines!(a_range_selects_outer_element_boxes_and_whole_text_units);

fn rtl_scroll_left_reports_the_reachable_negative_extent<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(
        "<!DOCTYPE html><div id=scroll><div id=child></div></div>",
    ));
    let _cssom = LiveryCssom::install(
        &mut runtime,
        &[
            "body { margin:0 } #scroll { direction:rtl;overflow:hidden;width:100px;height:40px }
           #child { width:300px;height:20px }",
        ],
        Device::screen(300.0, 300.0),
    );
    let out = run(
        &mut runtime,
        r#"
        const box = document.getElementById('scroll');
        const child = document.getElementById('child');
        const before = child.getBoundingClientRect().left;
        console.log([box.clientWidth, box.scrollWidth, box.scrollLeft].join());
        box.scrollLeft = -1000;
        console.log([box.scrollLeft, child.getBoundingClientRect().left - before].join());
        box.scrollLeft = 1000;
        console.log(box.scrollLeft);
    "#,
    );
    assert_eq!(out, ["100,300,0", "-200,200", "0"]);
}

both_engines!(rtl_scroll_left_reports_the_reachable_negative_extent);

fn an_image_keeps_its_place_when_its_container_is_moved<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse(
        "<!DOCTYPE html><html><body><div id=c><img id=i></div></body></html>",
    ));
    let css = "body { margin: 0; border: solid; border-width: 0 0 0 1px } \
               #c { border: 3px solid; margin: 7px 0 0 11px } \
               #i { display: block; width: 10px; height: 10px; margin: 2px }";
    let cssom = LiveryCssom::install(&mut runtime, &[css], Device::screen(300.0, 300.0));
    cssom.frame(&mut runtime, 300, 300).expect("frame");
    let out = run(
        &mut runtime,
        "var i = document.getElementById('i'), c = document.getElementById('c'); \
         console.log([i.x, i.y, document.body.offsetTop].join()); \
         c.style.transform = 'translate(40px, 40px)'; \
         console.log([i.x, i.y, i.getBoundingClientRect().x].join()); \
         i.style.display = 'none'; \
         console.log([i.x, i.y].join());",
    );
    assert_eq!(out, ["17,12,0", "17,12,57", "0,0"]);
}

both_engines!(an_image_keeps_its_place_when_its_container_is_moved);
