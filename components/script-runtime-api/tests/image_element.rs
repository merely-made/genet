// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! HTMLImageElement image requests: the load-event delay, load and error
//! events, the natural size, `decode()`, drawing into a canvas, and
//! origin-clean taint from opaque responses. Backends: Boa and Vano.

use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime};

struct Images(Vec<u8>);

impl FetchHandler for Images {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        let same = req.url.starts_with("https://a.test/");
        let cors_ok = req.url.contains("acao");
        let kind = match (same, req.mode.as_str()) {
            (true, _) => "basic",
            (false, "no-cors") => "opaque",
            (false, _) if cors_ok => "cors",
            _ => return FetchOutcome::network_error(),
        };
        if req.url.ends_with("/vector") {
            let body = br#"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2">
                <rect width="3" height="2" fill="blue"/>
            </svg>"#;
            let mut response = ok(kind, &req.url, body.to_vec());
            response
                .headers
                .push(("Content-Type".into(), "image/svg+xml; charset=UTF-8".into()));
            return response;
        }
        if !req.url.contains("red.png") {
            return FetchOutcome {
                status: 404,
                ..ok(kind, &req.url, Vec::new())
            };
        }
        ok(kind, &req.url, self.0.clone())
    }
}

fn ok(kind: &str, url: &str, body: Vec<u8>) -> FetchOutcome {
    FetchOutcome {
        network_error: false,
        status: 200,
        status_text: "OK".into(),
        response_type: kind.into(),
        url: url.into(),
        redirected: false,
        headers: Vec::new(),
        body,
    }
}

fn red_png() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([255, 0, 0, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn page<E: ScriptEngine>(html: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/page").unwrap();
    rt.set_fetch_handler(Box::new(Images(red_png())));
    rt.parse_document_interleaved(html, &NoScriptLoader);
    rt.run_event_loop(100).unwrap();
    rt
}

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) {
    let value = rt.eval(source).expect(source);
    assert_eq!(rt.value_to_string(&value).unwrap(), "true", "{source}");
}

fn load_delay_and_drawing<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<img id=i src=red.png><script>
           var log = [], i = document.getElementById('i');
           log.push('parsed:' + i.complete);
           i.onload = function() { log.push('img:' + i.naturalWidth + 'x' + i.naturalHeight); };
           window.onload = function() { log.push('window:' + i.complete); };
         </script>",
    );
    check(&mut rt, "log.join() === 'parsed:false,img:2x3,window:true'");
    check(
        &mut rt,
        "var c = document.createElement('canvas'), x = c.getContext('2d');
         x.drawImage(i, 0, 0);
         Array.from(x.getImageData(1, 2, 1, 1).data).join() === '255,0,0,255' && c.toDataURL().length > 6",
    );
    check(
        &mut rt,
        "i.width === 2 && i.currentSrc === 'https://a.test/red.png'",
    );
}

fn static_svg_sources<E: ScriptEngine>() {
    let mut rt = page::<E>("<img id=local src=/vector><img id=remote src=https://b.test/vector>");
    check(
        &mut rt,
        "var image = document.getElementById('local');
         var ctx = document.createElement('canvas').getContext('2d');
         ctx.drawImage(image, 0, 0);
         image.naturalWidth === 3 && image.naturalHeight === 2 &&
           Array.from(ctx.getImageData(2, 1, 1, 1).data).join() === '0,0,255,255'",
    );
    check(
        &mut rt,
        "ctx.drawImage(document.getElementById('remote'), 0, 0);
         try { ctx.getImageData(0, 0, 1, 1); false } catch (e) { e.name === 'SecurityError' }",
    );
}

fn errors_decode_and_taint<E: ScriptEngine>() {
    let mut rt = page::<E>("<body></body>");
    rt.eval(
        "var log = [];
         function load(src, cors) {
           var img = new Image();
           if (cors) img.crossOrigin = 'anonymous';
           img.onload = function() { log.push(src + ':load'); };
           img.onerror = function() { log.push(src + ':error'); };
           img.src = src;
           return img;
         }
         var missing = load('missing.png'), opaque = load('https://b.test/red.png'),
           shared = load('https://b.test/acao/red.png', true), refused = load('https://b.test/red.png', true);
         var decoded = 'pending';
         missing.decode().then(function() { decoded = 'resolved'; }, function(e) { decoded = e.name; });",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "log.sort().join() === ['missing.png:error', 'https://b.test/red.png:error', 'https://b.test/red.png:load', 'https://b.test/acao/red.png:load'].sort().join()",
    );
    check(&mut rt, "decoded === 'EncodingError'");
    check(
        &mut rt,
        "var x = document.createElement('canvas').getContext('2d');
         try { x.drawImage(missing, 0, 0); false } catch (e) { e.name === 'InvalidStateError' }",
    );
    check(
        &mut rt,
        "var clean = document.createElement('canvas'), cx = clean.getContext('2d');
         cx.drawImage(shared, 0, 0);
         cx.getImageData(0, 0, 1, 1).data[0] === 255",
    );
    check(
        &mut rt,
        "var dirty = document.createElement('canvas'), dx = dirty.getContext('2d');
         dx.drawImage(opaque, 0, 0);
         var names = [];
         [function() { dx.getImageData(0, 0, 1, 1); }, function() { dirty.toDataURL(); },
          function() { dirty.toBlob(function() {}); }].forEach(function(f) {
           try { f(); names.push('none'); } catch (e) { names.push(e.name); }
         });
         names.join() === 'SecurityError,SecurityError,SecurityError'",
    );
    // A pattern taints when it is drawn, and a canvas carries its taint as a source.
    check(
        &mut rt,
        "var p = document.createElement('canvas').getContext('2d'), pattern = p.createPattern(opaque, 'repeat');
         var before = (function() { try { p.getImageData(0, 0, 1, 1); return true; } catch (e) { return false; } })();
         p.fillStyle = pattern; p.fillRect(0, 0, 4, 4);
         var after = (function() { try { p.getImageData(0, 0, 1, 1); return false; } catch (e) { return e.name === 'SecurityError'; } })();
         var q = document.createElement('canvas').getContext('2d');
         q.drawImage(dirty, 0, 0);
         var carried = (function() { try { q.getImageData(0, 0, 1, 1); return false; } catch (e) { return true; } })();
         before && after && carried",
    );
}

fn review_fixes<E: ScriptEngine>() {
    let mut rt = page::<E>("<body><div id=d></div></body>");
    rt.eval(
        "var log = [];
         var i = new Image();
         i.onload = function() { log.push('first'); };
         i.src = 'red.png';
         // A page sweeping its timers must not cancel the image's tasks.
         for (var t = 0; t < 2000; t++) clearTimeout(t);
         var opaque = new Image(); opaque.src = 'https://b.test/red.png';
         var seen = 'pending';
         fetch('https://b.test/red.png', { mode: 'no-cors' }).then(function(r) {
           seen = r.type + ':' + (r.body === null) + ':' + Array.from(r.headers.keys()).length;
         });",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "log.join() === 'first'");
    // Script sees an opaque response with no body or headers.
    check(&mut rt, "seen === 'opaque:true:0'");
    // Natively made images get requests: clones, markup, detached subtrees.
    rt.eval(
        "var births = [];
         function watch(img, name) { img.onload = function() { births.push(name); }; }
         var clone = i.cloneNode(); watch(clone, 'clone');
         document.getElementById('d').innerHTML = '<img id=adj src=red.png>';
         watch(document.getElementById('adj'), 'markup');
         var detached = document.createElement('div');
         detached.innerHTML = '<img src=red.png>';
         watch(detached.firstChild, 'detached');",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "births.sort().join() === 'clone,detached,markup'");
    check(&mut rt, "clone.complete && clone.naturalWidth === 2");
    // A non-origin-clean bitmap is neither cloneable nor transferable.
    rt.eval(
        "var cloned = 'pending';
         createImageBitmap(opaque).then(function(b) {
           try { structuredClone(b); cloned = 'cloned'; } catch (e) { cloned = e.name; }
           try { structuredClone(b, { transfer: [b] }); cloned += ',moved'; } catch (e) { cloned += ',' + e.name; }
         }, function(e) { cloned = 'rejected:' + e.name; });",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "cloned === 'DataCloneError,DataCloneError'");
}

macro_rules! both { ($($f:ident => ($b:ident,$n:ident)),*) => { $(
    #[test] fn $b() { $f::<script_engine_boa::BoaEngine>(); }
    #[cfg(target_pointer_width="64")] #[test] fn $n() { $f::<script_engine_nova::NovaEngine>(); }
)* }; }
both! {
    load_delay_and_drawing => (load_delay_and_drawing_boa, load_delay_and_drawing_nova),
    static_svg_sources => (static_svg_sources_boa, static_svg_sources_nova),
    errors_decode_and_taint => (errors_decode_and_taint_boa, errors_decode_and_taint_nova),
    review_fixes => (review_fixes_boa, review_fixes_nova)
}
