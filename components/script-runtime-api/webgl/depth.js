// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function installDepth(prototype) {
    prototype.clearDepth = function(value) { send(contextState(this), 'clearDepth', number(value)); };
    prototype.depthFunc = function(value) {
      var ctx = contextState(this);
      if (arguments.length === 0) throw new TypeError('Depth comparison is required');
      send(ctx, 'depthFunc', u32(value));
    };
    prototype.depthMask = function(enabled) {
      var ctx = contextState(this);
      if (arguments.length === 0) throw new TypeError('Depth write mask is required');
      send(ctx, 'depthMask', +!!enabled);
    };
    prototype.polygonOffset = function(factor, units) {
      var ctx = contextState(this);
      if (arguments.length < 2) throw new TypeError('Polygon offset factor and units are required');
      send(ctx, 'polygonOffset', number(factor), number(units));
    };
    prototype.depthRange = function(near, far) {
      var ctx = contextState(this);
      if (arguments.length < 2) throw new TypeError('Near and far depths are required');
      send(ctx, 'depthRange', number(near), number(far));
    };
  }
