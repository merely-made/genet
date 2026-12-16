// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

function installRasterState(prototype) {
  prototype.cullFace = function(mode) { send(contextState(this), 'cullFace', u32(mode)); };
  prototype.frontFace = function(mode) { send(contextState(this), 'frontFace', u32(mode)); };
  prototype.lineWidth = function(width) {
    var ctx = contextState(this);
    if (arguments.length === 0) throw new TypeError('Line width is required');
    send(ctx, 'lineWidth', number(width));
  };
}
