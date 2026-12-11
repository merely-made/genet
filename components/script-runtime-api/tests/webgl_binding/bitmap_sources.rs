// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn bitmap_sources<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    #[cfg(feature = "canvas-codecs")]
    run_in_top(&mut rt, "var testSvgBitmap = true;");
    run_in_top(
        &mut rt,
        r#"
        var result = 'pending';
        (async function() {
          const gl = document.createElement('canvas').getContext('webgl2');
          const rgba = [19,98,250,255, 93,151,203,128, 37,114,205,0, 8,9,10,255];
          const data = new ImageData(new Uint8ClampedArray(rgba),2,2);
          function inspect(source,expected,label) {
            const t=gl.createTexture(), fb=gl.createFramebuffer();
            gl.bindTexture(gl.TEXTURE_2D,t);
            gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,source);
            gl.bindFramebuffer(gl.FRAMEBUFFER,fb);
            gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,t,0);
            const actual=new Uint8Array(source.width*source.height*4);
            gl.readPixels(0,0,source.width,source.height,gl.RGBA,gl.UNSIGNED_BYTE,actual);
            const error=gl.getError();
            if (error || String(actual)!==String(expected))
              throw new Error(label+': '+actual+' expected '+expected+' error '+error);
            gl.deleteFramebuffer(fb);
            gl.deleteTexture(t);
          }
          inspect(data,rgba,'direct ImageData');
          const promise = createImageBitmap(data,{premultiplyAlpha:'none'});
          data.data.fill(0);
          const straight=await promise;
          gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);
          gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL,true);
          inspect(straight,rgba,'snapshot preserves exact straight RGBA and ignores unpack transforms');

          const clone=structuredClone(straight);
          const flipped=await createImageBitmap(straight,{premultiplyAlpha:'none',imageOrientation:'flipY'});
          straight.close();
          inspect(clone,rgba,'local clone retains bitmap after donor closes');
          inspect(flipped,[...rgba.slice(8),...rgba.slice(0,8)],'nested bitmap flip keeps exact straight RGB');
          const cropped=await createImageBitmap(clone,-1,0,2,2,{
            premultiplyAlpha:'none',imageOrientation:'flipY'
          });
          inspect(cropped,[0,0,0,0,37,114,205,0, 0,0,0,0,19,98,250,255],
            'integer crop preserves transparent RGB inside bounds and pads only missing pixels');
          const resized=await createImageBitmap(clone,{
            premultiplyAlpha:'none',resizeWidth:4,resizeHeight:4,resizeQuality:'pixelated'
          });
          const bigger=[];
          for(let y=0;y<4;y++) for(let x=0;x<4;x++) {
            const at=4*(Math.floor(y/2)*2+Math.floor(x/2));
            bigger.push(...rgba.slice(at,at+4));
          }
          inspect(resized,bigger,'resampling preserves unassociated color');

          const premul=await createImageBitmap(clone,{premultiplyAlpha:'premultiply'});
          inspect(premul,[19,98,250,255,47,76,102,128, 0,0,0,0,8,9,10,255],
            'explicit premultiplication changes actual texel channels');
          const fromPremul=await createImageBitmap(premul,{premultiplyAlpha:'none'});
          inspect(fromPremul,[19,98,250,255,94,151,203,128, 0,0,0,0,8,9,10,255],
            'a premultiplied source no longer has recoverable transparent RGB');
          const c2d = new OffscreenCanvas(2,2).getContext('2d');
          c2d.drawImage(clone,0,0);
          if (String(c2d.getImageData(0,1,1,1).data)!=='0,0,0,0' ||
              String(c2d.getImageData(0,0,1,1).data)!=='19,98,250,255')
            throw new Error('Canvas2D still composites from the premultiplied projection');
          if (typeof testSvgBitmap !== 'undefined') {
            const svg = new Blob([
              '<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">',
              '<rect width="2" height="1" fill="red" opacity="0.5"/>',
              '<rect y="1" width="2" height="1" fill="blue"/></svg>'
            ],{type:'image/svg+xml;charset=utf-8'});
            const vector=await createImageBitmap(svg,{premultiplyAlpha:'none'});
            inspect(vector,[255,0,0,128,255,0,0,128, 0,0,255,255,0,0,255,255],
              'static SVG bitmap orientation and alpha');
            vector.close();
          }
          result='passed';
        })().catch(e => { result=String(e); });
        "#,
    );
    rt.run_event_loop(100).expect("bitmap promises");
    run_in_top(&mut rt, "if (result !== 'passed') throw new Error(result);");
}

#[test]
fn bitmap_sources_keep_straight_rgba_bole() {
    bitmap_sources::<BoaEngine>();
}

#[test]
fn bitmap_sources_keep_straight_rgba_vano() {
    bitmap_sources::<NovaEngine>();
}
