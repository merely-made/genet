#![cfg(feature = "livery")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use genet_host_api::{ResourceFetchResponse, ResourceFetcher, ResourceRequest, ResourceResponse};
use genet_scripted::{LiveryScriptedDocument, ScriptedDocumentOptions};
use script_engine_api::ScriptEngine;

const SITE: &str = "https://example.test/";

/// Style sheets by their paths on a site or by their whole addresses, and what a page asked for.
#[derive(Clone, Default)]
struct Site {
    sheets: BTreeMap<&'static str, &'static str>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl ResourceFetcher for Site {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.fetch_response(url).map(|response| response.bytes)
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        let path = url.strip_prefix(SITE).unwrap_or(url);
        self.asked.lock().expect("the list").push(path.to_owned());
        let text = self.sheets.get(path)?;
        let response = ResourceResponse::new(url, text.as_bytes().to_vec());
        Some(response.with_content_type("text/css"))
    }

    fn fetch_request(&self, _request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }
}

const HELPERS: &str = "<!DOCTYPE html><script>
    var lines = [];
    function log(...values) { lines.push(values.join(' ')); }
    function told(event) { log(event.target.id, event.type); }
    function at(id) { return document.getElementById(id); }
    function style(name) { return getComputedStyle(at('p'))[name]; }
    function make(name, id, properties) {
        const element = document.createElement(name);
        return Object.assign(element, { id, onload: told, onerror: told }, properties);
    }
    </script>";

struct Page<E: ScriptEngine> {
    document: LiveryScriptedDocument<E>,
    site: Site,
    now: f64,
}

impl<E: ScriptEngine> Page<E> {
    fn open(sheets: &[(&'static str, &'static str)], html: &str) -> Self {
        let site = Site {
            sheets: sheets.iter().copied().collect(),
            asked: Arc::default(),
        };
        let document = LiveryScriptedDocument::<E>::from_body_with_options(
            html,
            site.clone(),
            "https://example.test/dir/page",
            ScriptedDocumentOptions::default(),
        );
        let mut page = Self {
            document: document.expect("load the document"),
            site,
            now: 0.0,
        };
        page.turn(4);
        page
    }

    fn turn(&mut self, turns: u32) {
        for _ in 0..turns {
            self.now += 16.0;
            self.document.pump(self.now);
        }
    }

    /// The lines of the page since the last time.
    fn lines(&mut self) -> Vec<String> {
        let lines = self
            .document
            .evaluate_to_string("lines.splice(0).join('\\n')");
        let lines = lines.expect("the lines");
        lines.lines().map(str::to_owned).collect()
    }

    fn run(&mut self, script: &str) -> Vec<String> {
        self.document.evaluate_to_string(script).expect(script);
        self.turn(4);
        self.lines()
    }

    /// The paths that were asked for since the last time.
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.site.asked.lock().expect("the list"))
    }
}

/// The steps of the recorded page, each with its lines in the order of the alphabet.
fn steps(lines: &str) -> Vec<(&str, Vec<&str>)> {
    let mut steps = vec![("parsing", Vec::new())];
    for line in lines.lines() {
        if let Some(name) = line.strip_prefix("> ") {
            steps.push((name, Vec::new()));
        } else if let Some((_, lines)) = steps.last_mut() {
            let place = lines.partition_point(|&other| other < line);
            lines.insert(place, line);
        }
    }
    steps
}

/// The lines that the first step has more often than the second.
fn surplus<'a>(first: &[&'a str], second: &[&'a str]) -> Vec<&'a str> {
    let mut others = second.to_vec();
    let mut lines = first.to_vec();
    lines.retain(|line| {
        let place = others.iter().position(|other| other == line);
        place.map(|place| others.remove(place)).is_none()
    });
    lines
}

/// The steps where Chrome 159 doesn't do what the standard says, with the lines that are here and
/// not there, and those that are only there.
const AS_THE_STANDARD_SAYS: [(&str, &[&str], &[&str]); 4] = [
    (
        "parsing",
        &["parsed-deep error"],
        &["capture parsed-deep", "parsed-deep load"],
    ),
    (
        "the same text",
        &[
            "capture style",
            "capture style",
            "style load Event rules 1",
            "style load Event rules 1",
        ],
        &[],
    ),
    (
        "append with import and drop at once",
        &["capture style", "style load Event rules 1"],
        &[],
    ),
    (
        "missing href",
        &["link error Event no sheet"],
        &["link error Event rules 0"],
    ),
];

fn events_come_as_in_chrome<E: ScriptEngine>() {
    let sheets = [
        ("dir/good.css", "p { color: green; }"),
        ("dir/more.css", "@import \"good.css\"; p { width: 10px; }"),
        (
            "dir/broken.css",
            "@import \"missing.css\"; p { width: 20px; }",
        ),
        ("data:text/css,p{}", "p{}"),
    ];
    let mut page = Page::<E>::open(&sheets, include_str!("fixtures/style_events.html"));
    page.turn(800);
    let sent = page.lines().join("\n");
    let sent = steps(&sent);
    let recorded = steps(include_str!("fixtures/style_events.txt"));
    let mut differences = Vec::new();
    for ((step, sent), (name, lines)) in sent.iter().zip(&recorded) {
        assert_eq!(step, name);
        if sent != lines {
            differences.push((*step, surplus(sent, lines), surplus(lines, sent)));
        }
    }
    let known =
        AS_THE_STANDARD_SAYS.map(|(step, here, there)| (step, here.to_vec(), there.to_vec()));
    assert_eq!(differences, known);
    assert_eq!(sent.len(), recorded.len());
}

fn elements_with_nothing_to_load_come_first<E: ScriptEngine>() {
    let sheets = [("dir/a.css", ""), ("dir/b.css", "")];
    let mut page = Page::<E>::open(&sheets, HELPERS);
    let lines = page.run(
        "document.head.append(
            make('style', 'import', { textContent: '@import \"a.css\";' }),
            make('link', 'link', { rel: 'stylesheet', href: 'b.css' }),
            make('style', 'missing', { textContent: '@import \"c.css\";' }),
            make('style', 'plain', { textContent: 'p {}' }));
        Promise.resolve().then(() => log('promise'));
        log(document.styleSheets.length);",
    );
    assert_eq!(
        lines,
        [
            "4",
            "promise",
            "plain load",
            "import load",
            "link load",
            "missing error"
        ]
    );
}

fn scripts_of_the_parser_wait_for_the_sheets_before_them<E: ScriptEngine>() {
    let sheets = [("dir/a.css", "p { color: rgb(1, 2, 3) }")];
    let body = "<link id=a rel=stylesheet href=a.css onload=told(event)><p id=p>
        <script>log('one', style('color'));</script>
        <style id=plain>p {}</style>
        <script>at('plain').onload = told; log('two');</script>
        <script>document.write('<link id=b rel=stylesheet href=b.css onerror=told(event)>'); log('three');</script>
        <script>log('four'); addEventListener('load', () => log('window'));</script>
        <style id=last onload=told(event)></style>";
    let mut page = Page::<E>::open(&sheets, &format!("{HELPERS}{body}"));
    assert_eq!(
        page.lines(),
        [
            "a load",
            "one rgb(1, 2, 3)",
            "two",
            "three",
            "plain load",
            "b error",
            "four",
            "last load",
            "window",
        ]
    );
}

fn a_sheet_that_nobody_waits_for_is_loaded_late<E: ScriptEngine>() {
    let sheets = [("dir/a.css", "p { color: rgb(1, 2, 3) }")];
    let mut page = Page::<E>::open(&sheets, &format!("{HELPERS}<p id=p>"));
    let link =
        "make('link', 'a', { rel: 'stylesheet', href: 'a.css', onload: null, onerror: null })";
    assert!(
        page.run(&format!("document.head.append({link})"))
            .is_empty()
    );
    assert!(page.asked().is_empty());
    assert_eq!(page.run("log(style('color'))"), ["rgb(1, 2, 3)"]);
    assert_eq!(page.asked(), ["dir/a.css"]);
    assert!(page.run("at('a').onload = told").is_empty());
    let lines = page.run("at('a').href = './a.css'; at('a').onload = event => log(style('color'))");
    assert_eq!(lines, ["rgb(1, 2, 3)"]);
    assert_eq!(page.asked(), ["dir/a.css"]);
}

fn inserted_imports_load<E: ScriptEngine>() {
    let sheets = [
        ("dir/a.css", "p { color: rgb(1, 2, 3); width: 1px }"),
        ("other/a.css", "p { color: rgb(4, 5, 6) }"),
        ("other/b.css", "@import 'a.css'; p { width: 2px }"),
    ];
    let body =
        "<style id=s onload=told(event) onerror=told(event)>p { height: 3px }</style><p id=p>";
    let mut page = Page::<E>::open(&sheets, &format!("{HELPERS}{body}"));
    assert_eq!(page.lines(), ["s load"]);
    let lines = page.run(
        "var sheet = at('s').sheet;
        sheet.insertRule('@import url(a.css);');
        log(sheet.cssRules[0].styleSheet.cssRules.length, style('width'), style('height'));",
    );
    assert_eq!(lines, ["1 1px 3px", "s load"]);
    let lines = page.run(
        "var rule = sheet.cssRules[1];
        sheet.insertRule('@import url(/other/b.css) layer(under);', 1);
        var inner = sheet.cssRules[1].styleSheet;
        log(inner.href, inner.cssRules[0].styleSheet.href, style('width'), style('color'));
        sheet.deleteRule(0);
        log(style('width'), style('color'), sheet.cssRules[1] === rule, at('s').sheet === sheet);",
    );
    assert_eq!(
        lines,
        [
            "https://example.test/other/b.css https://example.test/other/a.css 1px rgb(1, 2, 3)",
            "2px rgb(4, 5, 6) true true",
            "s load",
        ]
    );
    assert_eq!(
        page.run("inner.insertRule('@import url(c.css);', 0)"),
        ["s error"]
    );
    assert_eq!(page.asked().last().map(String::as_str), Some("other/c.css"));
}

/// Apps with a router change the address of the page all the time.
fn sheets_stay_when_the_address_changes<E: ScriptEngine>() {
    let sheets = [
        ("dir/a.css", "p { width: 1px }"),
        ("other/a.css", "p { width: 7px }"),
    ];
    let body = "<style id=s>p { height: 1px; background: url(1.png) }</style>
        <link id=l rel=stylesheet href=a.css><p id=p><script>
        var [own, linked] = [at('s').sheet, at('l').sheet];
        var state = () => [style('height'), style('width'), style('backgroundImage'), at('s').sheet === own,
            at('l').sheet === linked, own.cssRules.length, linked.cssRules.length, at('l').href].join(' ');
        own.insertRule('p { height: 2px; background: url(2.png) }', 1);
        linked.insertRule('p { width: 2px }', 1);
        log(state());</script>";
    let mut page = Page::<E>::open(&sheets, &format!("{HELPERS}{body}"));
    assert_eq!(
        page.lines(),
        [
            "2px 2px url(\"https://example.test/dir/2.png\") true true 2 2 https://example.test/dir/a.css"
        ]
    );
    page.asked();
    let after = "2px 2px url(\"https://example.test/dir/2.png\") true true 2 2 https://example.test/other/a.css";
    let lines = page.run("history.pushState(null, '', '/other/page'); log(state());");
    assert_eq!(lines, [after]);
    let lines = page.run(
        "var base = document.createElement('base'); base.href = '/third/'; document.head.prepend(base);
        log(state()); own.insertRule('p { background: url(3.png) }', 2); log(style('backgroundImage'));
        document.body.append(Object.assign(document.createElement('style'), {
            textContent: 'p { background: url(4.png) }' }));
        log(style('backgroundImage'));",
    );
    assert_eq!(
        lines,
        [
            after.replace("other", "third").as_str(),
            "url(\"https://example.test/dir/3.png\")",
            "url(\"https://example.test/third/4.png\")",
        ]
    );
    assert!(page.asked().iter().all(|path| !path.ends_with(".css")));
}

fn pending_loads_follow_a_style_into_a_frame<E: ScriptEngine>() {
    let mut page = Page::<E>::open(&[], &format!("{HELPERS}<iframe id=f></iframe>"));
    let lines = page.run(
        "var child = at('f').contentDocument;
         var s = make('style', 'moved');
         s.onload = event => log(event.type, event.target === s, s.ownerDocument === child);
         document.head.append(s);
         child.head.append(s);",
    );
    assert_eq!(lines, ["load true true", "load true true"]);
    page.document
        .evaluate("document.head.append(s);")
        .expect("queue a load in the outer document");
    page.document
        .evaluate("child.adoptNode(s);")
        .expect("move it before the task runs");
    page.turn(4);
    assert_eq!(page.lines(), ["load true true"]);
    assert!(page.run("").is_empty());
}

fn frames_and_shadow_trees_tell_their_own_elements<E: ScriptEngine>() {
    let body = "<iframe srcdoc=\"<style id=inner onload=parent.told(event)></style>\"></iframe><div id=host></div>";
    let mut page = Page::<E>::open(&[], &format!("{HELPERS}{body}"));
    assert_eq!(page.lines(), ["inner load"]);
    let lines = page.run(
        "addEventListener('load', event => log('outside', event.target.id), true);
        var root = at('host').attachShadow({ mode: 'open' });
        root.addEventListener('load', event => log('tree', event.target.id), true);
        root.append(make('style', 'shadow'));
        var frame = document.querySelector('iframe').contentDocument;
        var moved = make('style', 'moved');
        frame.head.append(moved);",
    );
    assert_eq!(lines, ["tree shadow", "shadow load", "moved load"]);
    let lines = page.run(
        "root.append(frame.adoptNode(moved));
        var other = document.implementation.createHTMLDocument('');
        other.head.append(make('style', 'elsewhere'), make('link', 'a', { rel: 'stylesheet', href: 'a.css' }));
        var template = document.createElement('template');
        template.content.append(make('style', 'template'));
        document.body.append(template);",
    );
    assert_eq!(lines, ["tree moved", "moved load", "elsewhere load"]);
}

macro_rules! on_both_engines {
    ($($name:ident),+ $(,)?) => {
        mod bole {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_boa::BoaEngine>();
            })+
        }

        #[cfg(all(genet_vano, target_pointer_width = "64"))]
        mod vano {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_nova::NovaEngine>();
            })+
        }
    };
}

on_both_engines!(
    events_come_as_in_chrome,
    elements_with_nothing_to_load_come_first,
    scripts_of_the_parser_wait_for_the_sheets_before_them,
    a_sheet_that_nobody_waits_for_is_loaded_late,
    inserted_imports_load,
    sheets_stay_when_the_address_changes,
    pending_loads_follow_a_style_into_a_frame,
    frames_and_shadow_trees_tell_their_own_elements,
);
