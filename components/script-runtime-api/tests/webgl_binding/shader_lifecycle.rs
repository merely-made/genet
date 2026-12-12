// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn attached_shader_lifetime_preserves_the_executable_bole() {
    shader_lifetime::<BoaEngine>();
}

#[test]
fn attached_shader_lifetime_preserves_the_executable_vano() {
    shader_lifetime::<NovaEngine>();
}

fn shader_lifetime<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
      function check(value, why) { if (!value) throw new Error(why); }
      for (var profile of ['webgl','webgl2']) {
        function context() {
          var canvas = document.createElement('canvas');
          canvas.width = canvas.height = 2;
          return canvas.getContext(profile);
        }
        var gl = context(), other = context();
        var vertex = gl.createShader(gl.VERTEX_SHADER), fragment = gl.createShader(gl.FRAGMENT_SHADER);
        var vertexSource = '// Keep this source verbatim.\nattribute vec2 a; void main(){ gl_Position=vec4(a,0.,1.); }';
        gl.shaderSource(vertex, vertexSource);
        gl.shaderSource(fragment, 'precision mediump float; void main(){gl_FragColor=vec4(0.,1.,0.,1.);}');
        gl.compileShader(vertex);
        gl.compileShader(fragment);
        check(gl.getShaderSource(vertex) === vertexSource, 'exact original source');
        check(gl.getShaderParameter(vertex,gl.SHADER_TYPE) === gl.VERTEX_SHADER, 'shader type');

        var program = gl.createProgram(), foreign = other.createShader(other.VERTEX_SHADER);
        check(gl.getAttachedShaders(program).length === 0, 'empty program');
        gl.validateProgram(program);
        check(gl.getProgramParameter(program,gl.VALIDATE_STATUS) === false &&
              gl.getProgramInfoLog(program).length > 0, 'unlinked validation');
        gl.validateProgram(other.createProgram());
        check(gl.getError() === gl.INVALID_OPERATION, 'foreign validation');
        gl.attachShader(program,vertex);
        gl.attachShader(program,fragment);
        gl.attachShader(program,gl.createShader(gl.VERTEX_SHADER));
        check(gl.getError() === gl.INVALID_OPERATION, 'duplicate native stage');
        var list = gl.getAttachedShaders(program);
        check(list.includes(vertex) && list.includes(fragment) && list !== gl.getAttachedShaders(program), 'identity and fresh list');
        gl.detachShader(program,foreign);
        check(gl.getError() === gl.INVALID_OPERATION, 'foreign shader reports GL error');

        gl.linkProgram(program);
        check(gl.getProgramParameter(program,gl.LINK_STATUS), gl.getProgramInfoLog(program));
        check(gl.getProgramParameter(program,gl.VALIDATE_STATUS) === false, 'before validation');
        gl.validateProgram(program);
        check(gl.getProgramParameter(program,gl.VALIDATE_STATUS) === true, 'validated before use');
        gl.useProgram(program);
        var buffer = gl.createBuffer(), slot = gl.getAttribLocation(program,'a');
        gl.bindBuffer(gl.ARRAY_BUFFER,buffer);
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.vertexAttribPointer(slot,2,gl.FLOAT,false,0,0);
        gl.enableVertexAttribArray(slot);

        gl.deleteShader(vertex);
        check(gl.getShaderParameter(vertex,gl.DELETE_STATUS), 'deleted shader is held by the program');
        check(gl.getAttachedShaders(program).includes(vertex), 'attached zombie keeps its wrapper');
        gl.detachShader(program,vertex);
        check(gl.getAttachedShaders(program)[0] === fragment, 'detach updates attachment list');
        check(gl.getShaderSource(vertex) === null && gl.getError() === gl.INVALID_VALUE, 'retired shader reclaimed');
        gl.drawArrays(gl.TRIANGLES,0,3);
        var pixel = new Uint8Array(4);
        gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
        check(pixel.join(',') === '0,255,0,255' && gl.getError() === gl.NO_ERROR, 'detaching preserves shader execution');
        gl.linkProgram(program);
        check(gl.getProgramParameter(program,gl.LINK_STATUS) === false, 'missing stage fails a new link');
        check(gl.getProgramParameter(program,gl.VALIDATE_STATUS) === false, 'relink resets validation');

        var mixed = gl.createProgram();
        gl.shaderSource(fragment, 'precision mediump float; uniform sampler2D flatTex; uniform samplerCube cubeTex;' +
            'void main(){ gl_FragColor=texture2D(flatTex,vec2(0.5))+textureCube(cubeTex,vec3(1.0)); }');
        gl.compileShader(fragment);
        gl.attachShader(mixed, fragment);
        var vs = gl.createShader(gl.VERTEX_SHADER);
        gl.shaderSource(vs, vertexSource);
        gl.compileShader(vs);
        gl.attachShader(mixed, vs);
        gl.linkProgram(mixed);
        check(gl.getProgramParameter(mixed,gl.LINK_STATUS), gl.getProgramInfoLog(mixed));
        gl.validateProgram(mixed);
        check(gl.getProgramParameter(mixed,gl.VALIDATE_STATUS) === false &&
              gl.getProgramInfoLog(mixed).length > 0, 'sampler type conflict');
        gl.useProgram(mixed);
        gl.uniform1i(gl.getUniformLocation(mixed, 'cubeTex'), 1);
        gl.validateProgram(mixed);
        check(gl.getProgramParameter(mixed,gl.VALIDATE_STATUS) === true &&
              gl.getProgramInfoLog(mixed) === '' && gl.getError() === gl.NO_ERROR, 'separate units');
      }
    "#,
    );
}
