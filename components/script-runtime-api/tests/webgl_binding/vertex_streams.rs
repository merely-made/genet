// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn vertex_streams<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function verify(profile) {
          const canvas=document.createElement('canvas');
          canvas.width=canvas.height=4;
          const gl=canvas.getContext(profile);
          function check(ok,label) { if (!ok) throw new Error(profile+': '+label); }
          function shader(type,source) {
            const s=gl.createShader(type);
            gl.shaderSource(s,source);
            gl.compileShader(s);
            check(gl.getShaderParameter(s,gl.COMPILE_STATUS),gl.getShaderInfoLog(s));
            return s;
          }
          function program(vs,fs,bind) {
            const p=gl.createProgram();
            gl.attachShader(p,shader(gl.VERTEX_SHADER,vs));
            gl.attachShader(p,shader(gl.FRAGMENT_SHADER,fs));
            bind(p);
            gl.linkProgram(p);
            return p;
          }
          function upload(target,bytes) {
            const b=gl.createBuffer();
            gl.bindBuffer(target,b);
            gl.bufferData(target,bytes,gl.STATIC_DRAW);
            return b;
          }
          function array(i,values,n) {
            const b=upload(gl.ARRAY_BUFFER,new Float32Array(values));
            gl.vertexAttribPointer(i,n,gl.FLOAT,false,0,0);
            gl.enableVertexAttribArray(i);
            return b;
          }
          function pixel(label,expected) {
            const rgba=new Uint8Array(4);
            gl.readPixels(2,2,1,1,gl.RGBA,gl.UNSIGNED_BYTE,rgba);
            const err=gl.getError();
            check(!err && String(rgba)===expected,label+': '+rgba+', error '+err);
          }
          const limit=gl.getParameter(gl.MAX_VERTEX_ATTRIBS);
          check(limit===16,'expected 16 locations on downlevel test device');
          let attrs='', sum='0.0';
          for(let i=1;i<limit;i++) {
            attrs+='attribute float a'+i+'; ';
            sum+=' + a'+i+' * '+i+'.0';
          }
          const legacy=program('attribute vec2 p; '+attrs+'varying mediump float ok; '+
            'void main(){gl_Position=vec4(p,0.,1.); ok=('+sum+' == 1240.0 ? 1.0 : 0.0);}',
            'varying mediump float ok; void main(){gl_FragColor=vec4(1.0-ok,ok,0.,1.);}',
            p=>{
              gl.bindAttribLocation(p,0,'p');
              for(let i=1;i<limit;i++) gl.bindAttribLocation(p,limit-i,'a'+i);
            });
          check(gl.getProgramParameter(legacy,gl.LINK_STATUS),gl.getProgramInfoLog(legacy));
          gl.useProgram(legacy);
          const pos=[-1,-1,3,-1,-1,3];
          array(0,pos,2);
          for(let i=1;i<limit;i++) array(limit-i,[i,i,i],1);
          gl.drawArrays(gl.TRIANGLES,0,3);
          pixel('sixteen independent arrays','0,255,0,255');
          const interleaved=[];
          for(let v=0;v<3;v++) {
            interleaved.push(pos[v*2],pos[v*2+1]);
            for(let i=1;i<limit;i++) interleaved.push(i);
          }
          upload(gl.ARRAY_BUFFER,new Float32Array(interleaved));
          gl.vertexAttribPointer(0,2,gl.FLOAT,false,68,0);
          for(let i=1;i<limit;i++) gl.vertexAttribPointer(limit-i,1,gl.FLOAT,false,68,4*(i+1));
          upload(gl.ELEMENT_ARRAY_BUFFER,new Uint16Array([2,0,1]));
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawElements(gl.TRIANGLES,3,gl.UNSIGNED_SHORT,0);
          pixel('interleaved indexed layout','0,255,0,255');
          for(let i=1;i<limit;i++) {
            gl.disableVertexAttribArray(limit-i);
            gl.vertexAttrib1f(limit-i,i);
          }
          gl.vertexAttrib1f(15,0);
          gl.drawArrays(gl.TRIANGLES,0,3);
          pixel('current value changes without a layout change','255,0,0,255');
          gl.vertexAttrib1f(15,1);
          gl.drawArrays(gl.TRIANGLES,0,3);
          pixel('fifteen generic values','0,255,0,255');
          // Two free runs of four and three slots: a greedy assignment
          // of the mat3 at zero would strand the second mat2.
          let scalars='', terms='0.0';
          for(let i=0;i<9;i++) {
            scalars+='attribute float s'+i+';';
            terms+='+s'+i;
          }
          const fragmented=(fits)=>program(
            'attribute mat3 a; attribute mat2 b; attribute mat2 c;'+scalars+
            'void main(){gl_Position=vec4(a[0].x+b[0].x+c[0].x+'+terms+');}',
            'void main(){gl_FragColor=vec4(1.);}',p=>{
              for(let i=0;i<9;i++) {
                const slot=fits ? (i===0?4:i+7) : Math.min(2*i+1,7+i);
                gl.bindAttribLocation(p,slot,'s'+i);
              }
            });
          const fit=fragmented(true);
          check(gl.getProgramParameter(fit,gl.LINK_STATUS),gl.getProgramInfoLog(fit));
          check(gl.getAttribLocation(fit,'a')===5,'mat3 uses the three-slot hole');
          const impossible=fragmented(false);
          check(!gl.getProgramParameter(impossible,gl.LINK_STATUS),'fragmented slots cannot fit a matrix');
          if(profile!=='webgl2') return;

          let extra='', add='0.0';
          for(let i=1;i<=10;i++) {
            extra+='layout(location='+i+') in float n'+i+'; ';
            add+='+n'+i;
          }
          const vs='#version 300 es\n'+extra+
            'layout(location=0) in vec2 pos; layout(location=11) in float inst; '+
            'in mat3x2 m; layout(location=15) in uint exact; out vec4 result; '+
            'void main(){gl_Position=vec4(pos,0.,1.); vec2 v=m*vec3(1.,2.,4.); '+
            'result=vec4(v,inst,exact==16777217u ? '+add+' : 0.0);}';
          const fs='#version 300 es\nprecision highp float; in vec4 result; out vec4 color; '+
            'void main(){color=(result==vec4(27.,34.,9.,55.))?vec4(0.,1.,0.,1.):vec4(1.,0.,0.,1.);}';
          const bad=program(vs,fs,p=>gl.bindAttribLocation(p,13,'m'));
          check(!gl.getProgramParameter(bad,gl.LINK_STATUS),'matrix overlaps explicit integer slot');
          const p=program(vs,fs,p=>{
            gl.bindAttribLocation(p,12,'m');
            gl.transformFeedbackVaryings(p,['result'],gl.INTERLEAVED_ATTRIBS);
          });
          check(gl.getProgramParameter(p,gl.LINK_STATUS),gl.getProgramInfoLog(p));
          check(gl.getAttribLocation(p,'m')===12,'matrix base');
          const count=gl.getProgramParameter(p,gl.ACTIVE_ATTRIBUTES);
          let matrix;
          for(let i=0;i<count;i++) {
            const a=gl.getActiveAttrib(p,i);
            if(a.name==='m') matrix=a;
          }
          check(count===14 && matrix && matrix.size===1 && matrix.type===gl.FLOAT_MAT3x2,'matrix reflection');
          gl.useProgram(p);
          array(0,[0,0,...pos],2);
          for(let i=1;i<=10;i++) array(i,[0,i,i,i],1);
          array(11,[7,9],1);
          gl.vertexAttribDivisor(11,2);
          for(let i=0;i<3;i++) {
            const pair=[1+i*2,2+i*2];
            array(12+i,[0,0,...pair,...pair,...pair],2);
          }
          upload(gl.ARRAY_BUFFER,new Uint32Array([0,16777217,16777217,16777217]));
          gl.vertexAttribIPointer(15,1,gl.UNSIGNED_INT,0,0);
          gl.enableVertexAttribArray(15);
          const capture=upload(gl.TRANSFORM_FEEDBACK_BUFFER,36*4);
          gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER,0,capture);
          gl.beginTransformFeedback(gl.TRIANGLES);
          gl.drawArraysInstanced(gl.TRIANGLES,1,3,3);
          gl.endTransformFeedback();
          pixel('rectangular columns, integer and divisor','0,255,0,255');
          const data=new Float32Array(36);
          gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER,0,data);
          for(let i=0;i<9;i++) {
            const row=data.slice(i*4,i*4+4);
            check(String(row)===(i<6?'27,34,7,55':'27,34,9,55'),'capture '+i+': '+row);
          }
          // Feed a GPU-written column back into a packed draw. The CPU
          // mirror was allocated with zeros and cannot supply this value.
          gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER,0,null);
          gl.bindBuffer(gl.ARRAY_BUFFER,capture);
          gl.vertexAttribPointer(12,2,gl.FLOAT,false,16,0);
          const second=upload(gl.TRANSFORM_FEEDBACK_BUFFER,12*4);
          gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER,0,second);
          gl.beginTransformFeedback(gl.TRIANGLES);
          gl.drawArrays(gl.TRIANGLES,1,3);
          gl.endTransformFeedback();
          const replay=new Float32Array(12);
          gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER,0,replay);
          check(String(replay)==='53,66,7,55,53,66,7,55,53,66,7,55','GPU-written column: '+replay);
          pixel('GPU-written column in raster','255,0,0,255');
          // A short final column must reject before raster or capture.
          array(14,[5,6],2);
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawArrays(gl.TRIANGLES,1,3);
          check(gl.getError()===gl.INVALID_OPERATION,'missing matrix column range');
          pixel('rejected draw leaves framebuffer untouched','0,0,0,0');
        }
        verify('webgl');
        verify('webgl2');
        "#,
    );
}

#[test]
fn sixteen_vertex_locations_bole() {
    vertex_streams::<BoaEngine>();
}

#[test]
fn sixteen_vertex_locations_vano() {
    vertex_streams::<NovaEngine>();
}
