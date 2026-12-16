// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn private_webgl_identity<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
      function check(ok, message) { if (!ok) throw new Error(message); }
      function rejects(f, message) {
        try { f(); } catch (error) { if (error instanceof TypeError) return; throw error; }
        throw new Error(message);
      }
      function invalid(gl, f, message) {
        f();
        check(gl.getError() === gl.INVALID_OPERATION, message);
      }
      check(Object.getOwnPropertyNames(globalThis).filter(function(name) {
              return name.indexOf('__webgl_') === 0;
            }).length === 0 &&
            typeof __webgl_dispatch === 'undefined' &&
            Object.getOwnPropertyDescriptor(globalThis, '__webgl_dispatch') === undefined,
            'native sink visible');
      var a = __createWebGLContext(4, 4), b = __createWebGLContext(4, 4);
      check(a && b && a !== b && !('_ctx' in a), 'private context identity');
      rejects(function(){ WebGLRenderingContext.prototype.clear.call({_ctx: 0}, 0); },
              'forged context accepted');
      rejects(function(){ WebGLRenderingContext.prototype.texParameteri.call({}, 0, 0, 0); },
              'forged no-op receiver accepted');
      rejects(function(){ new WebGLBuffer(); }, 'public resource constructor accepted');
      var ab = a.createBuffer(), bb = b.createBuffer();
      check(a.TEXTURE31 === a.TEXTURE0 + 31, 'texture unit constants');
      check(!a.isBuffer(ab), 'buffer exists before first bind');
      a.bindBuffer(a.ARRAY_BUFFER, ab);
      b.bindBuffer(b.ARRAY_BUFFER, bb);
      check(a.isBuffer(ab) && !a.isBuffer(bb), 'buffer owner');
      rejects(function(){ a.bindBuffer(a.ARRAY_BUFFER, {_id: 1}); }, 'duck buffer accepted');
      rejects(function(){ a.bindBuffer(a.ARRAY_BUFFER, Object.create(WebGLBuffer.prototype)); },
              'prototype buffer accepted');
      invalid(a, function(){ a.bindBuffer(a.ARRAY_BUFFER, bb); }, 'foreign buffer accepted');
      a._ctx = 1; a._id = 9000; ab._id = 9000;
      a.clearColor(1, 0, 0, 1); a.clear(a.COLOR_BUFFER_BIT);
      b.clearColor(0, 0, 1, 1); b.clear(b.COLOR_BUFFER_BIT);
      var ap = (p => (a.readPixels(0, 0, 1, 1, a.RGBA, a.UNSIGNED_BYTE, p), p))(new Uint8Array(4)), bp = (p => (b.readPixels(0, 0, 1, 1, b.RGBA, b.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
      check(ap[0] === 255 && ap[2] === 0 && bp[0] === 0 && bp[2] === 255,
            'modified ctx redirected drawing');
      a.bindBuffer(a.ARRAY_BUFFER, ab);
      a.bufferData(a.ARRAY_BUFFER, new Float32Array([0, 1, 2, 3]).subarray(1, 3), a.STATIC_DRAW);
      a.viewport(NaN, 0, 1, 1);
      a.viewport(0, 0, -1, 1); check(a.getError() === a.INVALID_VALUE, 'negative viewport size');
      var bs = b.createShader(b.VERTEX_SHADER), bprog = b.createProgram(), bt = b.createTexture();
      invalid(a, function(){ a.shaderSource(bs, 'void main(){}'); }, 'foreign shader accepted');
      invalid(a, function(){ a.useProgram(bprog); }, 'foreign program accepted');
      invalid(a, function(){ a.bindTexture(a.TEXTURE_2D, bt); }, 'foreign texture accepted');
      var changedShader = a.createShader(a.VERTEX_SHADER);
      invalid(a, function(){ a.shaderSource(changedShader, {toString:function(){
        a.deleteShader(changedShader); return 'void main(){}';
      }}); }, 'shader deletion during source coercion accepted');
      function linked(gl) {
        var vs=gl.createShader(gl.VERTEX_SHADER),fs=gl.createShader(gl.FRAGMENT_SHADER);
        gl.shaderSource(vs,'attribute vec2 p;void main(){gl_Position=vec4(p,0.0,1.0);}');
        gl.shaderSource(fs,'precision mediump float;uniform vec4 u;void main(){gl_FragColor=u;}');
        gl.compileShader(vs);gl.compileShader(fs);
        var program=gl.createProgram();gl.attachShader(program,vs);gl.attachShader(program,fs);
        gl.linkProgram(program);
        check(gl.getShaderParameter(vs,gl.COMPILE_STATUS) &&
              gl.getShaderParameter(fs,gl.COMPILE_STATUS) &&
              gl.getProgramParameter(program,gl.LINK_STATUS), 'shader/link diagnostics');
        return program;
      }
      var aprog=linked(a), validBprog=linked(b);
      var aloc=a.getUniformLocation(aprog,'u'), bloc=b.getUniformLocation(validBprog,'u');
      check(a.getUniformLocation(aprog,'u') !== aloc, 'uniform wrapper identity');
      check(aloc !== null && bloc !== null, 'uniform locations');
      invalid(a, function(){ a.uniform4f(bloc,1,0,0,1); }, 'foreign uniform location accepted');
      a.useProgram(aprog); aloc._loc=999;
      a.uniform4f(aloc,1,0,0,1);
      invalid(a, function(){ a.uniform4f(aloc,{valueOf:function(){
        a.linkProgram(aprog); return 1;
      }},0,0,1); }, 'uniform relink during value coercion accepted');
      invalid(a, function(){ a.uniform4f(aloc,1,0,0,1); }, 'stale uniform location accepted');
      a.deleteBuffer(ab);
      check(!a.isBuffer(ab), 'deleted buffer still live');
      invalid(a, function(){ a.bindBuffer(a.ARRAY_BUFFER, ab); }, 'stale buffer accepted');
    "#,
    );
}

#[test]
fn private_webgl_identity_boa() {
    private_webgl_identity::<BoaEngine>();
}

#[test]
fn private_webgl_identity_nova() {
    private_webgl_identity::<NovaEngine>();
}

fn borrowed_webgl_method_uses_receiver_realm<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    run_in_top(
        &mut rt,
        "var frame=document.createElement('iframe');frame.srcdoc='<body></body>';document.body.appendChild(frame);",
    );
    rt.run_event_loop(100).expect("initialize child");
    let child = rt
        .frame_realms(rt.top_realm())
        .first()
        .map(|(_, realm)| *realm)
        .expect("child realm");
    rt.host_in_realm(child)
        .expect("child host")
        .borrow_mut()
        .webgl_factory = Some(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
      var heldCreator = frame.contentWindow.__createWebGLContext;
      var heldChildTypeError = frame.contentWindow.TypeError;
      var heldGl = heldCreator(4, 4);
      if (!heldGl) throw new Error('child context missing');
      WebGLRenderingContext.prototype.clearColor.call(heldGl, 0, 1, 0, 1);
      WebGLRenderingContext.prototype.clear.call(heldGl, heldGl.COLOR_BUFFER_BIT);
      var pixel = (p => (heldGl.readPixels(0, 0, 1, 1, heldGl.RGBA, heldGl.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
      if (pixel[0] !== 0 || pixel[1] !== 255 || pixel[2] !== 0)
        throw new Error('borrowed method missed child host');
      var topGl = __createWebGLContext(4, 4);
      var topOes = topGl.getExtension('OES_vertex_array_object');
      var childOes = WebGLRenderingContext.prototype.getExtension.call(heldGl, 'OES_vertex_array_object');
      var childVao = topOes.createVertexArrayOES.call(childOes);
      topOes.bindVertexArrayOES.call(childOes, childVao);
      if (childOes !== heldGl.getExtension('OES_vertex_array_object') || childOes === topOes ||
          heldGl.getParameter(childOes.VERTEX_ARRAY_BINDING_OES) !== childVao ||
          !topOes.isVertexArrayOES.call(childOes, childVao) || topOes.isVertexArrayOES(childVao))
        throw new Error('borrowed extension method did not use its receiver realm');
      var topLoss = topGl.getExtension('WEBGL_lose_context');
      var childLoss = WebGLRenderingContext.prototype.getExtension.call(heldGl, 'WEBGL_lose_context');
      topLoss.loseContext.call(childLoss);
      if (!heldGl.isContextLost() || topGl.isContextLost() || !topGl.createBuffer())
        throw new Error('loss retired the wrong host slot');
      frame.remove();
    "#,
    );
    rt.run_event_loop(100).expect("retire child");
    run_in_top(
        &mut rt,
        r#"
      var refused = false;
      try { WebGLRenderingContext.prototype.clear.call(heldGl, heldGl.COLOR_BUFFER_BIT); }
      catch (error) { refused = error instanceof TypeError; }
      if (!refused) throw new Error('held child context remained live after teardown');
      refused = false;
      try { topOes.isVertexArrayOES.call(childOes, childVao); }
      catch (error) { refused = error instanceof TypeError; }
      if (!refused) throw new Error('held child extension remained live after teardown');
      refused = false;
      try { topLoss.restoreContext.call(childLoss); }
      catch (error) { refused = error instanceof TypeError; }
      if (!refused) throw new Error('retired loss extension remained live');
      refused = false;
      try { heldCreator(4, 4); }
      catch (error) { refused = error instanceof heldChildTypeError; }
      if (!refused) throw new Error('retired child creator remained live');
    "#,
    );
}

#[test]
fn borrowed_webgl_method_uses_receiver_realm_boa() {
    borrowed_webgl_method_uses_receiver_realm::<BoaEngine>();
}

#[test]
fn borrowed_webgl_method_uses_receiver_realm_nova() {
    borrowed_webgl_method_uses_receiver_realm::<NovaEngine>();
}

#[test]
fn snapshot_retires_inherited_webgl_context_nova() {
    let mut template = Runtime::<NovaEngine>::new().expect("runtime");
    template.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut template,
        "var inheritedGl=__createWebGLContext(4,4);if(!inheritedGl)throw new Error('template context');",
    );
    let mut clone = template.snapshot_clone().expect("snapshot");
    clone.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut clone,
        r#"
      var refused=false;
      try { inheritedGl.clear(inheritedGl.COLOR_BUFFER_BIT); }
      catch(error) { refused=error instanceof TypeError; }
      if(!refused)throw new Error('snapshot reused donor context');
      var freshGl=__createWebGLContext(4,4);
      if(!freshGl)throw new Error('fresh context refused');
      freshGl.clearColor(1,0,0,1);freshGl.clear(freshGl.COLOR_BUFFER_BIT);
      if((p => (freshGl.readPixels(0, 0, 1, 1, freshGl.RGBA, freshGl.UNSIGNED_BYTE, p), p))(new Uint8Array(4))[0]!==255)
        throw new Error('fresh context did not draw');
      if(typeof __webgl_clear!=='undefined')throw new Error('snapshot exposed sink');
    "#,
    );
    run_in_top(
        &mut template,
        "inheritedGl.clearColor(0,0,1,1);inheritedGl.clear(inheritedGl.COLOR_BUFFER_BIT);if((p => (inheritedGl.readPixels(0, 0, 1, 1, inheritedGl.RGBA, inheritedGl.UNSIGNED_BYTE, p), p))(new Uint8Array(4))[2]!==255)throw new Error('donor retired');",
    );
}
