// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

function installStencil(P) {
  P.clearStencil = function(value) { send(contextState(this), 'clearStencil', i32(value)); };
  P.stencilMask = function(mask) { send(contextState(this), 'stencilMask', u32(mask)); };
  P.stencilMaskSeparate = function(face, mask) {
    send(contextState(this), 'stencilMaskSeparate', u32(face), u32(mask));
  };
  P.stencilFunc = function(func, ref, mask) {
    send(contextState(this), 'stencilFunc', u32(func), i32(ref), u32(mask));
  };
  P.stencilFuncSeparate = function(face, func, ref, mask) {
    send(contextState(this), 'stencilFuncSeparate', u32(face), u32(func), i32(ref), u32(mask));
  };
  P.stencilOp = function(fail, depthFail, pass) {
    send(contextState(this), 'stencilOp', u32(fail), u32(depthFail), u32(pass));
  };
  P.stencilOpSeparate = function(face, fail, depthFail, pass) {
    send(contextState(this), 'stencilOpSeparate', u32(face), u32(fail), u32(depthFail), u32(pass));
  };
}
