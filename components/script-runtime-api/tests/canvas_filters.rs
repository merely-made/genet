// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The shared Canvas filter binding, command buffer and real CPU surface.

use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime};

fn filters<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.parse_document_interleaved(
        r#"<body><svg><filter id="green"><feColorMatrix type="matrix"
           values="0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 1 0"/></filter>
           <filter id="sensitive"><feFlood flood-color="currentColor"/></filter>
           </svg></body>"#,
        &NoScriptLoader,
    );
    let value = rt.eval(r#"
        (function() {
          function check(v, reason) { if (!v) throw new Error(reason); }
          var c = document.createElement('canvas');
          c.width = 80; c.height = 40;
          var a = c.getContext('2d'), b = new OffscreenCanvas(80, 40).getContext('2d');
          var input = {name:'dropShadow', dx:30, dy:0, stdDeviation:0, floodColor:'lime'};
          var shadow = new CanvasFilter(input);
          input.dx = 0;
          [a, b].forEach(function(ctx) {
            function pixel(x) { return ctx.getImageData(x, 15, 1, 1).data; }
            ctx.filter = shadow;
            ctx.save();
            ctx.filter = 'blur(  2px)';
            ctx.filter = 'blur(10)';
            check(ctx.filter === 'blur(  2px)', 'invalid CSS overwrote valid CSS');
            ctx.restore();
            ctx.filter = 'initial';
            check(ctx.filter === shadow && String(shadow) === '[object CanvasFilter]', 'filter identity');
            ctx.fillStyle = 'red';
            ctx.fillRect(5, 5, 15, 20);
            check(pixel(10)[0] === 255 && pixel(40)[1] === 255, 'snapshot or restore');
            ctx.clearRect(0, 0, 80, 40);
            ctx.filter = 'drop-shadow(30px 0 blue)';
            ctx.fillRect(5, 5, 15, 20);
            check(pixel(40)[2] === 255, 'CSS shadow');
            ctx.clearRect(0, 0, 80, 40);
            ctx.filter = new CanvasFilter([input, {name:'gaussianBlur', stdDeviation:[3, 2]}]);
            ctx.fillRect(5, 5, 15, 20);
            check(pixel(21)[3] > 0 && pixel(21)[3] < 128, 'apply blur after shadow');
            ctx.reset();
            check(ctx.filter === 'none', 'reset');
            function draw(filter) {
              ctx.clearRect(0, 0, 80, 40);
              ctx.filter = filter;
              ctx.fillStyle = 'red';
              ctx.fillRect(5, 5, 15, 20);
              return pixel(10);
            }
            var green = draw('url(#green)');
            check(green[0] === 0 && green[1] === 255, 'same-document matrix');
            var tinted = draw('invert(100%) brightness(50%) opacity(.5)');
            check(tinted[0] === 0 && Math.abs(tinted[1]-128) < 3 && tinted[3] === 128, 'CSS list');
            var table = [0, 0.25];
            var transfer = new CanvasFilter({name:'componentTransfer',
              funcR:{type:'table', tableValues:table}, funcG:{type:'linear', intercept:1}});
            table[1] = 1;
            tinted = draw(transfer);
            check(tinted[0] === 64 && tinted[1] === 255, 'transfer snapshot');
            draw(new CanvasFilter({name:'convolveMatrix', kernelMatrix:[[1, 0, 0]], edgeMode:'none'}));
            check(pixel(4)[0] === 255 && pixel(19)[3] === 0, 'kernel direction');
            var noise = draw(new CanvasFilter({name:'turbulence', type:'fractalNoise',
              baseFrequency:[0.03, 0.05], numOctaves:3, seed:11}));
            check(noise[3] > 0 && noise[3] < 255 && noise[0] !== noise[1], 'turbulence');
            ctx.reset();
            ctx.globalAlpha = 0.5;
            ctx.beginLayer({filter:'invert(1)'});
            ctx.fillStyle = 'red';
            ctx.fillRect(0, 0, 20, 20);
            ctx.beginLayer({filter:{name:'colorMatrix', type:'saturate', values:1}});
            ctx.fillRect(5, 5, 20, 20);
            ctx.endLayer();
            ctx.endLayer();
            check(pixel(10)[1] === 255 && pixel(10)[3] === 128, 'isolated group opacity');
            ctx.reset();
          });
          a.filter = 'url(#sensitive)';
          a.getImageData(0, 0, 1, 1); // Setting a filter is not a draw.
          a.fillRect(0, 0, 10, 10);
          var blocked = false;
          try { a.getImageData(0, 0, 1, 1); } catch(e) { blocked = e.name === 'SecurityError'; }
          check(blocked, 'SVG color taint');
          var rejected = 0;
          [{name:'gaussianBlur', stdDeviation: [1, NaN]}, {name:'dropShadow', floodColor: 'bogus'},
           {name:'colorMatrix', values: [1]}, {name:'turbulence', baseFrequency: -1},
           {name:'componentTransfer', funcA: {exponent: Infinity}},
           {name:'convolveMatrix', kernelMatrix: [[1, 1], [2]]}].forEach(function(bad) {
            try { new CanvasFilter([input, bad]); } catch (e) { if (e instanceof TypeError) rejected++; }
          });
          return rejected === 6 && typeof __canvas2dFilter === 'undefined';
        })()
    "#).unwrap();
    assert_eq!(rt.value_to_string(&value).unwrap(), "true");
}

#[test]
fn filters_boa() {
    filters::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn filters_nova() {
    filters::<script_engine_nova::NovaEngine>();
}

fn graphs<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/page").unwrap();
    rt.parse_document_interleaved(
        r#"<body><svg>
          <filter id="branches" filterUnits="userSpaceOnUse" x="0" y="0" width="80px" height="40px">
            <feOffset id="move" in="SourceAlpha" dx="20" result="shift"/>
            <feFlood id="paint" flood-color="lime" result="ink"/>
            <feComposite in="ink" in2="shift" operator="in"/>
            <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode/></feMerge>
          </filter>
          <filter id="mix" color-interpolation-filters="sRGB"
                  filterUnits="userSpaceOnUse" x="0" y="0" width="80" height="40">
            <feFlood flood-color="lime" result="ink"/>
            <feBlend in="SourceGraphic" in2="ink" mode="screen" result="yellow"/>
            <feComposite in="yellow" in2="ink" operator="arithmetic" k2="0.5" k3="0.5"
                         x="0%" y="0%" width="25%" height="100%"/>
          </filter>
          <filter id="box" filterUnits="objectBoundingBox" primitiveUnits="objectBoundingBox"
                  x="0" y="0" width=".4" height="1">
            <feOffset dx=".25"/>
          </filter>
          <filter id="repeated" filterUnits="userSpaceOnUse" x="0" y="0" width="80" height="40">
            <feOffset x="0" y="0" width="20" height="20" result="cell"/>
            <feTile in="cell" x="0" y="0" width="80" height="40"/>
          </filter>
          <filter id="diffuse">
            <feDiffuseLighting surfaceScale="2" lighting-color="lime">
              <feDistantLight azimuth="0" elevation="90"/>
            </feDiffuseLighting>
          </filter>
          <filter id="specular">
            <feSpecularLighting surfaceScale="2" specularExponent="4" lighting-color="blue">
              <feDistantLight elevation="90"/>
            </feSpecularLighting>
          </filter>
          <filter id="bad"><feOffset in="forward"/><feFlood result="forward"/></filter>
          <filter id="unsafe"><feFlood style="flood-color:currentColor"/></filter>
          <filter id="grow" filterUnits="userSpaceOnUse" x="0" y="0" width="80" height="40">
            <feMorphology operator="dilate" radius="3 0"/>
            <feDisplacementMap in2="SourceGraphic" scale="0"/>
          </filter>
        </svg></body>"#,
        &NoScriptLoader,
    );
    let value = rt
        .eval(
            r#"
      (function() {
        var ctx = new OffscreenCanvas(80, 40).getContext('2d');
        function assertPixel(x, expected, reason) {
          var p = ctx.getImageData(x, 8, 1, 1).data;
          for (var i = 0; i < 4; i++)
            if (Math.abs(p[i] - expected[i]) > 2) throw new Error(reason + ': ' + Array.from(p));
        }
        var red = [255,0,0,255], clear = [0,0,0,0];
        function draw() { ctx.fillRect(5, 5, 10, 10); }
        ctx.fillStyle = 'red';
        var saved = new CanvasFilter('url(#branches)');
        ctx.filter = saved;
        draw();
        ctx.save();
        ctx.filter = 'none';
        document.getElementById('move').setAttribute('dx', '40');
        document.getElementById('paint').setAttribute('style', 'flood-color:blue');
        ctx.restore();
        if (ctx.filter !== saved) throw new Error('restored the wrong filter');
        draw();
        assertPixel(8, red, 'merge SourceGraphic');
        assertPixel(28, [0,255,0,255], 'snapshot of initial shifted alpha');
        assertPixel(48, [0,0,255,255], 'live style and offset after restore');
        ctx.clearRect(0, 0, 80, 40);
        ctx.filter = 'url(#mix)';
        draw();
        assertPixel(8, [128,255,0,255], 'screen + arithmetic in sRGB');
        assertPixel(28, clear, 'primitive subregion');
        document.getElementById('mix').setAttribute('color-interpolation-filters', 'linearRGB');
        draw();
        assertPixel(8, [188,255,0,255], 'linearRGB arithmetic');
        ctx.clearRect(0, 0, 80, 40);
        ctx.filter = 'url(#grow)';
        draw();
        assertPixel(3, red, 'morphology and implicit input');
        assertPixel(1, clear, 'morphology radius');
        ctx.clearRect(0, 0, 80, 40);
        // The filter reference box is the 80x40 canvas, not the 10x10 source.
        ctx.filter = 'url(#box)';
        draw();
        assertPixel(8, clear, 'object bounding box offset');
        assertPixel(28, red, 'quarter-canvas shift');
        assertPixel(33, clear, 'fractional filter region');
        ctx.clearRect(0, 0, 80, 40);
        ctx.filter = 'url(#repeated)';
        draw();
        assertPixel(48, red, 'tile repeats primitive region');
        assertPixel(18, clear, 'tile includes transparent border');
        ctx.clearRect(0, 0, 80, 40);
        ctx.filter = 'url(#diffuse)';
        draw();
        assertPixel(8, [0,255,0,255], 'diffuse normal under overhead light');
        ctx.clearRect(0, 0, 80, 40);
        ctx.filter = 'url(#specular)';
        draw();
        assertPixel(8, [0,0,255,255], 'specular normal under overhead light');
        ctx.clearRect(0, 0, 80, 40);
        ctx.filter = 'invert(1) url(#bad) opacity(0)';
        draw();
        assertPixel(8, red, 'invalid reference must discard the whole list');
        ctx.filter = 'url(#missing) url(#unsafe)';
        draw();
        try { ctx.getImageData(0, 0, 1, 1); return false; }
        catch (e) { return e.name === 'SecurityError'; }
      })()
    "#,
        )
        .unwrap();
    assert_eq!(rt.value_to_string(&value).unwrap(), "true");
}

struct FilterImages;

impl FetchHandler for FilterImages {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        let kind = if req.url == "https://a.test/image.svg" {
            "basic"
        } else if req.url == "https://b.test/image.svg" && req.mode == "no-cors" {
            "opaque"
        } else {
            return FetchOutcome::network_error();
        };
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".into(),
            response_type: kind.into(),
            url: req.url,
            redirected: false,
            headers: vec![("Content-Type".into(), "image/svg+xml".into())],
            body: br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
              <rect width="4" height="4" fill="blue"/></svg>"#
                .to_vec(),
        }
    }
}

fn images<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/page").unwrap();
    rt.set_fetch_handler(Box::new(FilterImages));
    rt.parse_document_interleaved(
        r#"<body><svg><filter id="bitmap" filterUnits="userSpaceOnUse" x="0" y="0" width="20" height="20">
          <feImage id="resource" href="image.svg" preserveAspectRatio="none"/>
        </filter></svg></body>"#,
        &NoScriptLoader,
    );
    rt.eval(
        "var x = document.createElement('canvas').getContext('2d'); x.filter = 'url(#bitmap)';",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    let value = rt
        .eval("x.fillRect(0,0,20,20); Array.from(x.getImageData(10,10,1,1).data).join()")
        .unwrap();
    assert_eq!(rt.value_to_string(&value).unwrap(), "0,0,255,255");
    rt.eval("document.getElementById('resource').setAttribute('href','https://b.test/image.svg'); x.fillRect(0,0,20,20);").unwrap();
    rt.run_event_loop(100).unwrap();
    let value = rt.eval("x.fillRect(0,0,20,20); try { x.getImageData(0,0,1,1); false } catch(e) { e.name === 'SecurityError' }").unwrap();
    assert_eq!(rt.value_to_string(&value).unwrap(), "true");
}

#[test]
fn graphs_boa() {
    graphs::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn graphs_nova() {
    graphs::<script_engine_nova::NovaEngine>();
}

#[test]
fn filter_images_boa() {
    images::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn filter_images_nova() {
    images::<script_engine_nova::NovaEngine>();
}
