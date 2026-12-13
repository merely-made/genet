// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The shared Canvas filter binding, command buffer and real CPU surface.

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn filters<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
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
            check(pixel(21)[3] === 0, 'unsupported graph must not apply a subset');
            ctx.reset();
            check(ctx.filter === 'none', 'reset');
          });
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
