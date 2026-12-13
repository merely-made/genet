// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The shared Canvas filter binding, command buffer and real CPU surface.

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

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
