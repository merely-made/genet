use genet_livery::Device;
use genet_scripted::LiveryCssom;
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const CSS: &str = "body { margin: 0; } \
    #box { width: 50px; height: 40px; padding: 1px 2px 3px 4px; border: 5px solid; } \
    #tall { writing-mode: vertical-rl; width: 30px; height: 20px; } \
    #inner { width: 10px; height: 10px; }";

const HTML: &str = "<!DOCTYPE html><html><body>\
    <div id=box><div id=inner></div></div><div id=tall></div><span id=text>words</span>\
    </body></html>";

struct Page<E: ScriptEngine> {
    runtime: Runtime<E>,
    _cssom: LiveryCssom,
}

impl<E: ScriptEngine> Page<E> {
    fn new(script: &str) -> Self {
        let mut runtime = Runtime::<E>::new().expect("runtime");
        runtime.load_dom(&StaticDocument::parse(HTML));
        let cssom = LiveryCssom::install(&mut runtime, &[CSS], Device::screen(200.0, 100.0));
        cssom.frame(&mut runtime, 200, 100).expect("first frame");
        runtime.set_viewport_size(200.0, 100.0);
        runtime
            .eval(
                "var log = []; function by(id) { return document.getElementById(id); } \
                 function sizes(entries) { return Array.from(entries, function(e) { \
                   return e.target.id + ' ' + e.contentRect.width + 'x' + e.contentRect.height; }).join(','); }",
            )
            .expect("helpers");
        runtime.eval(script).expect("script");
        Self {
            runtime,
            _cssom: cssom,
        }
    }

    fn turn(&mut self) -> String {
        self.runtime.update_observations().expect("update step");
        self.said("log.splice(0).join('|')")
    }

    fn said(&mut self, expression: &str) -> String {
        let value = self.runtime.eval(expression).expect("script");
        self.runtime.value_to_string(&value).expect("text")
    }
}

fn a_changed_size_is_reported_once<E: ScriptEngine>() {
    let mut page = Page::<E>::new(
        "var o = new ResizeObserver(function(entries, observer) { \
           log.push(sizes(entries) + ' ' + (this === o && observer === o)); }); \
         o.observe(by('box')); o.observe(by('text')); o.observe(by('box'));",
    );
    assert_eq!(page.turn(), "box 50x40 true");
    assert_eq!(page.turn(), "");
    page.said("by('box').style.width = '60px'");
    assert_eq!(page.turn(), "box 60x40 true");
    page.said("by('box').style.color = 'red'; by('box').style.borderWidth = '1px'");
    assert_eq!(page.turn(), "");
    page.said("by('box').style.display = 'none'");
    assert_eq!(page.turn(), "box 0x0 true");
    page.said("o.unobserve(by('box')); by('box').style.display = ''");
    assert_eq!(page.turn(), "");
}

fn entries_know_all_boxes<E: ScriptEngine>() {
    let mut page = Page::<E>::new(
        "function show(entries) { entries.forEach(function(e) { \
           var r = e.contentRect, c = e.contentBoxSize, b = e.borderBoxSize[0], d = e.devicePixelContentBoxSize[0]; \
           log.push([e.target.id, r.left, r.top, r.width, r.height, c[0].inlineSize, c[0].blockSize, \
             b.inlineSize, b.blockSize, d.inlineSize, c.length, Object.isFrozen(c), e.contentBoxSize === c].join()); }); } \
         var o = new ResizeObserver(show); o.observe(by('box')); o.observe(by('tall')); \
         new ResizeObserver(function() { log.push('border'); }).observe(by('box'), { box: 'border-box' });",
    );
    assert_eq!(
        page.turn(),
        "box,4,1,50,40,50,40,66,54,50,1,true,true|tall,0,0,30,20,20,30,20,30,20,1,true,true|border"
    );
    page.said("by('box').style.paddingLeft = '14px'");
    assert_eq!(page.turn(), "border");
}

fn changes_made_by_a_callback_reach_deeper_elements_only<E: ScriptEngine>() {
    let mut page = Page::<E>::new(
        "addEventListener('error', function(event) { log.push(event.message); }); \
         var grown = 0; \
         var o = new ResizeObserver(function(entries) { log.push(sizes(entries)); \
           if (grown++ < 2) { by('inner').style.width = 10 + grown + 'px'; by('box').style.width = 50 + grown + 'px'; } }); \
         o.observe(by('box'));  o.observe(by('inner'));",
    );
    assert_eq!(
        page.turn(),
        "box 50x40,inner 10x10|inner 11x10|ResizeObserver loop completed with undelivered notifications."
    );
    assert_eq!(page.turn(), "box 52x40,inner 12x10");
    assert_eq!(page.turn(), "");
}

fn mistakes_are_refused_and_errors_reported<E: ScriptEngine>() {
    let mut page = Page::<E>::new(
        "function kind(f) { try { f(); return 'none'; } catch (e) { return e.name; } } \
         var o = new ResizeObserver(function() { log.push('ran'); throw new Error('mine'); }); \
         log.push([kind(function() { ResizeObserver(function() {}); }), kind(function() { new ResizeObserver(); }), \
           kind(function() { new ResizeObserver({}); }), kind(function() { o.observe(document); }), \
           kind(function() { o.observe(by('box'), { box: 'margin-box' }); }), kind(function() { o.unobserve({}); }), \
           kind(function() { new ResizeObserverEntry(); }), kind(function() { o.disconnect.call({}); }), \
           ResizeObserver.length, o.observe.length].join()); \
         addEventListener('error', function(event) { log.push(event.error.message); event.preventDefault(); }); \
         o.observe(by('box'));",
    );
    assert_eq!(
        page.turn(),
        "TypeError,TypeError,TypeError,TypeError,TypeError,TypeError,TypeError,TypeError,1,1|ran|mine"
    );
}

macro_rules! both_engines {
    ($($name:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both_engines!(
    a_changed_size_is_reported_once,
    entries_know_all_boxes,
    changes_made_by_a_callback_reach_deeper_elements_only,
    mistakes_are_refused_and_errors_reported,
);
