#[allow(dead_code)]
#[path = "support/sheets.rs"]
mod sheets;

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};
use sheets::Sheets;

const HELPERS: &str = "
    var lines = [];
    function log() { lines.push([].join.call(arguments, ' ')); }
    function told(event) { log(event.target.id, event.type); }
    function make(id, answer) {
        var style = document.createElement('style');
        style.id = id;
        if (answer) style.dataset.sheet = answer;
        return style;
    }
    function add(id, answer) {
        var style = make(id, answer);
        style.onload = style.onerror = told;
        return document.body.appendChild(style);
    }";

fn page<E: ScriptEngine>(sheets: &Sheets) -> Runtime<E> {
    let mut rt = sheets::page::<E>(sheets);
    rt.eval(HELPERS).expect("helpers");
    rt
}

/// Runs a script and then the tasks of the page, and gives what it logged.
fn run<E: ScriptEngine>(rt: &mut Runtime<E>, script: &str) -> String {
    rt.eval(script).expect(script);
    rt.run_event_loop(50).expect("tasks");
    let lines = rt.eval("lines.splice(0).join(', ')").expect("lines");
    rt.value_to_string(&lines).expect("text")
}

fn an_element_tells_how_it_went<E: ScriptEngine>() {
    let mut rt = page::<E>(&Sheets::default());
    let lines = run(
        &mut rt,
        "function describe(event) {
            log(event.constructor.name, event.type, event.target.id, event.currentTarget === event.target,
                event.bubbles, event.cancelable, event.composed, event.isTrusted);
        }
        [['one', 'at hand'], ['two', 'missing']].forEach(function(answer) {
            var style = make(answer[0], answer[1]);
            style.addEventListener('load', describe);
            style.addEventListener('error', describe);
            document.body.append(style);
        });
        document.body.append(make('nothing'));
        document.addEventListener('load', function(event) { log('around', event.eventPhase); }, true);
        Promise.resolve().then(function() { log('promise'); });
        log('end');",
    );
    assert_eq!(
        lines,
        "end, promise, around 1, Event load one true false false false true, around 1, \
         Event error two true false false false true"
    );
}

fn a_style_element_tells_after_each_change<E: ScriptEngine>() {
    let mut rt = page::<E>(&Sheets::default());
    let cases = [
        (
            "var style = add('s', 'at hand'); style.append('p {}'); style.append('b {}')",
            "s load, s load, s load",
        ),
        ("style.lastChild.data = 'i {}'", "s load"),
        ("style.firstChild.remove()", "s load"),
        ("style.append(document.createComment(''))", "s load"),
        ("style.append(document.createDocumentFragment())", ""),
        (
            "style.textContent = 'a {}'; style.textContent = 'b {}'",
            "s load, s load, s load, s load",
        ),
        ("style.textContent = ''", "s load"),
        ("style.textContent = ''", ""),
        (
            "style.title = style.media = 'screen'; style.className = 'a'",
            "",
        ),
        ("style.type = 'text/plain'", ""),
        ("style.type = 'TEXT/css'", "s load"),
        ("style.type = 'text/css'", "s load"),
        ("style.remove()", ""),
        ("style.textContent = 'p {}'", ""),
        ("document.body.append(style)", "s load"),
        (
            "document.body.prepend(style); document.body.append(style)",
            "s load, s load",
        ),
        (
            "var box = document.createElement('div'); box.append(style); document.body.append(box)",
            "s load",
        ),
        ("document.body.prepend(box)", "s load"),
        ("box.remove()", ""),
        (
            "document.createElement('template').content.append(style)",
            "",
        ),
        (
            "add('a', 'loaded'); add('b', 'missing'); add('c', 'at hand')",
            "c load, a load, b error",
        ),
        ("add('d', 'missing').append('p {}')", "d load, d error"),
        ("add('e', 'missing').remove()", "e load"),
        (
            "var once = add('once', 'at hand'); once.append('p {}'); once.append('i {}');
             once.onload = function(event) { told(event); once.onload = null; }",
            "once load",
        ),
    ];
    for (script, expected) in cases {
        assert_eq!(run(&mut rt, script), expected, "{script}");
    }
}

fn links_follow_their_attributes<E: ScriptEngine>() {
    let mut rt = page::<E>(&Sheets::default());
    let link = "var link = document.createElement('link');
        link.id = 'l'; link.dataset.sheet = 'loaded'; link.onload = link.onerror = told;
        document.head.append(link)";
    assert_eq!(run(&mut rt, link), "");
    let cases = [
        ("link.rel = 'stylesheet'", ""),
        ("link.href = 'a.css'", "l load"),
        ("link.href = 'a.css'", ""),
        ("link.href = './a.css'", "l load"),
        ("link.href = 'b.css'; link.href = 'c.css'", "l load"),
        (
            "link.media = 'print'; link.title = 't'; link.removeAttribute('title')",
            "",
        ),
        ("link.disabled = true", ""),
        ("link.disabled = false", "l load"),
        ("link.rel = 'icon'", ""),
        ("link.rel = 'icon StyleSheet'", "l load"),
        ("link.type = 'text/plain'", ""),
        ("link.removeAttribute('type')", "l load"),
        ("link.removeAttribute('href')", ""),
        ("link.href = ''", ""),
        (
            "link.dataset.sheet = 'missing'; link.href = 'd.css'",
            "l error",
        ),
        ("link.remove()", ""),
        ("document.head.append(link)", "l error"),
    ];
    for (script, expected) in cases {
        assert_eq!(run(&mut rt, script), expected, "{script}");
    }
}

fn only_elements_that_somebody_listens_to_are_asked<E: ScriptEngine>() {
    let sheets = Sheets::default();
    let mut rt = page::<E>(&sheets);
    let asked = || std::mem::take(&mut *sheets.asked.borrow_mut()).join(" ");
    run(
        &mut rt,
        "var style = document.body.appendChild(make('one', 'loaded'))",
    );
    assert_eq!(asked(), "");
    run(&mut rt, "style.setAttribute('onload', 'told(event)')");
    assert_eq!(asked(), "");
    assert_eq!(
        run(
            &mut rt,
            "document.body.append(style, make('two', 'loaded'))"
        ),
        "one load"
    );
    assert_eq!(asked(), "one");
    run(
        &mut rt,
        "document.head.addEventListener('load', told); document.head.append(make('three', 'at hand'))",
    );
    assert_eq!(asked(), "three");
    run(
        &mut rt,
        "document.head.removeEventListener('load', told); document.head.append(make('four', 'at hand'))",
    );
    assert_eq!(asked(), "");
    let lines = run(
        &mut rt,
        "addEventListener('error', told, true); document.head.append(make('five', 'missing'))",
    );
    assert_eq!((lines.as_str(), asked().as_str()), ("five error", "five"));
}

fn detached_styles_wait_through_collection<E: ScriptEngine>() {
    let mut rt = page::<E>(&Sheets::default());
    rt.eval(
        "add('heard', 'at hand').remove();
             document.head.appendChild(make('unheard')).remove();",
    )
    .expect("append and remove");
    rt.collect_garbage();
    rt.run_microtasks();
    rt.collect_garbage();
    assert_eq!(run(&mut rt, ""), "heard load");
    rt.collect_garbage();
    assert_eq!(run(&mut rt, ""), "");
}

fn parser_sheets_count_listeners_at_the_load_barrier<E: ScriptEngine>() {
    for (subscribe, immediate, finished) in [
        ("", "window", "window"),
        ("s.onload = told", "", "s load, window"),
    ] {
        let sheets = Sheets::default();
        let mut rt = Runtime::<E>::new().expect("runtime");
        sheets.install(&mut rt);
        let html = format!(
            "<style id=s data-sheet='at hand'></style><script>{HELPERS}
             var s = document.getElementById('s');
             document.addEventListener('DOMContentLoaded', () => {{ {subscribe} }});
             addEventListener('load', () => {{ log('window'); s.onload = told; }});
             </script>"
        );
        rt.parse_document_interleaved(&html, &NoScriptLoader);
        rt.run_microtasks();
        let lines = rt.eval("lines.join(', ')").expect("lines");
        assert_eq!(
            rt.value_to_string(&lines).unwrap(),
            immediate,
            "{subscribe}"
        );
        assert_eq!(run(&mut rt, ""), finished, "{subscribe}");
    }
}

fn the_window_waits_for_its_sheets<E: ScriptEngine>() {
    let sheets = Sheets::default();
    let mut rt = Runtime::<E>::new().expect("runtime");
    sheets.install(&mut rt);
    let html = format!(
        "<script>{HELPERS} onload = function() {{ log('window'); }};
         document.addEventListener('DOMContentLoaded', function() {{ log('content'); }});</script>
         <style id=a data-sheet=loaded onload=told(event)></style>
         <style id=b data-sheet='at hand' onload=told(event)></style>
         <script>log('script')</script>
         <style id=c data-sheet='at hand' onload=told(event)></style>
         <script>log('next')</script>
         <link id=d rel=stylesheet href=d.css data-sheet=missing onerror=told(event)>
         <style id=e data-sheet=loaded onload=\"told(event); add('late', 'loaded')\"></style>"
    );
    rt.parse_document_interleaved(&html, &NoScriptLoader);
    let before = "b load, a load, script, next, ";
    let lines = run(&mut rt, "");
    assert!(lines.starts_with(before), "{lines}");
    let mut last: Vec<_> = lines[before.len()..].split(", ").collect();
    assert_eq!(last.pop(), Some("window"));
    last.sort_unstable();
    assert_eq!(
        last,
        ["c load", "content", "d error", "e load", "late load"]
    );
}

macro_rules! backend {
    ($module:ident, $engine:ty, $($case:ident),+ $(,)?) => {
        mod $module {
            $(
                #[test]
                fn $case() {
                    super::$case::<$engine>();
                }
            )+
        }
    };
}

macro_rules! both {
    ($($case:ident),+ $(,)?) => {
        backend!(boa, script_engine_boa::BoaEngine, $($case),+);
        #[cfg(target_pointer_width = "64")]
        backend!(nova, script_engine_nova::NovaEngine, $($case),+);
    };
}

both!(
    an_element_tells_how_it_went,
    a_style_element_tells_after_each_change,
    links_follow_their_attributes,
    only_elements_that_somebody_listens_to_are_asked,
    detached_styles_wait_through_collection,
    parser_sheets_count_listeners_at_the_load_barrier,
    the_window_waits_for_its_sheets,
);
