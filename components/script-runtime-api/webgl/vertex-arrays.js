// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function installVertexArrays(P) {
    var divisorName = 'VERTEX_ATTRIB_ARRAY_DIVISOR';
    define(WebGL2RenderingContext, divisorName, { value: 0x88FE, enumerable: true });
    define(WebGL2RenderingContext.prototype, divisorName, { value: 0x88FE, enumerable: true });
    P.enableVertexAttribArray = function(index) {
      var ctx = contextState(this);
      send(ctx, 'enableVertexAttribArray', u32(index));
    };
    P.disableVertexAttribArray = function(index) {
      if (!arguments.length) throw new TypeError('Vertex attribute index required');
      send(contextState(this), 'disableVertexAttribArray', u32(index));
    };
    P.getVertexAttrib = function(index, pname) {
      if (arguments.length < 2) throw new TypeError('Vertex attribute query requires an index and a parameter');
      var ctx = contextState(this);
      return decodeQuery(ctx, send(ctx, 'getVertexAttrib', u32(index), u32(pname)), 'buffer');
    };
    P.getVertexAttribOffset = function(index, pname) {
      if (arguments.length < 2) throw new TypeError('Vertex attribute query requires an index and a parameter');
      var reply = send(contextState(this), 'getVertexAttribOffset', u32(index), u32(pname));
      return reply === null ? 0 : N(reply);
    };
    [1, 2, 3, 4].forEach(function(width) {
      P['vertexAttrib' + width + 'f'] = function(index, x, y, z, w) {
        if (arguments.length <= width) throw new TypeError('Vertex attribute values required');
        var ctx = contextState(this);
        send(ctx, 'vertexAttrib', u32(index), number(x), width > 1 ? number(y) : 0,
          width > 2 ? number(z) : 0, width > 3 ? number(w) : 1);
      };
      P['vertexAttrib' + width + 'fv'] = function(index, value) {
        if (arguments.length < 2 || value == null) throw new TypeError('Vertex attribute list required');
        var ctx = contextState(this), list = new F32(value);
        send(ctx, 'vertexAttribList', u32(index), width, list);
      };
    });
    function vertexArrayContext(value) {
      var ctx = contextState(value);
      if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
      return ctx;
    }
    var P2 = WebGL2RenderingContext.prototype;
    P2.vertexAttribIPointer = function(index, size, type, stride, offset) {
      var ctx = vertexArrayContext(this);
      if (arguments.length < 5) throw new TypeError('Integer vertex attribute pointer requires five arguments');
      send(ctx, 'vertexAttribIPointer', u32(index), i32(size), u32(type), i32(stride), number(offset));
    };
    function installIntegerAttrib(name, signed, ArrayType, typeName) {
      P2[name] = function(index, x, y, z, w) {
        var ctx = vertexArrayContext(this);
        if (arguments.length < 5) throw new TypeError('Four integer vertex attribute values required');
        index = u32(index);
        send(ctx, 'vertexAttribIValue', index, +signed, bytes(new ArrayType([x, y, z, w])));
      };
      P2[name + 'v'] = function(index, values) {
        var ctx = vertexArrayContext(this);
        if (arguments.length < 2) throw new TypeError('Integer vertex attribute list required');
        index = u32(index);
        send(ctx, 'vertexAttribIValue', index, +signed, bytes(typedInput(values, ArrayType, typeName)));
      };
    }
    installIntegerAttrib('vertexAttribI4i', true, I32, 'Int32Array');
    installIntegerAttrib('vertexAttribI4ui', false, U32, 'Uint32Array');
    WebGL2RenderingContext.prototype.vertexAttribDivisor = function(index, divisor) {
      var ctx = vertexArrayContext(this);
      if (arguments.length < 2) throw new TypeError('Vertex attribute index and divisor required');
      send(ctx, 'vertexAttribDivisor', u32(index), u32(divisor));
    };
    WebGL2RenderingContext.prototype.drawElementsInstanced = function(mode, count, type, offset, instances) {
      var ctx = vertexArrayContext(this);
      if (arguments.length < 5) throw new TypeError('Indexed instanced draw requires five arguments');
      if (!ctx.lost) send(ctx, 'drawElementsInstanced', u32(mode), i32(count), u32(type), number(offset), i32(instances));
    };
    WebGL2RenderingContext.prototype.drawRangeElements = function(mode, start, end, count, type, offset) {
      var ctx = vertexArrayContext(this);
      if (arguments.length < 6) throw new TypeError('Indexed range draw requires six arguments');
      var drawMode = u32(mode);
      // WebGL permits ignoring the range hints; actual indices still receive
      // the same bounds and state checks as drawElements.
      u32(start);
      u32(end);
      var drawCount = i32(count), indexType = u32(type), byteOffset = number(offset);
      if (!ctx.lost) send(ctx, 'drawElements', drawMode, drawCount, indexType, byteOffset);
    };
    WebGL2RenderingContext.prototype.createVertexArray = function() {
      var ctx = vertexArrayContext(this);
      return ctx.lost ? null : ctx.wrapQueryResult(ctx, 'vertexArray', send(ctx, 'createVertexArray'));
    };
    WebGL2RenderingContext.prototype.bindVertexArray = function(vao) {
      var ctx = vertexArrayContext(this);
      if (!arguments.length) throw new TypeError('Vertex array required');
      if (!ctx.lost) send(ctx, 'bindVertexArray', resourceId(ctx, vao, 'vertexArray', true));
    };
    WebGL2RenderingContext.prototype.deleteVertexArray = function(vao) {
      var ctx = vertexArrayContext(this);
      if (!arguments.length) throw new TypeError('Vertex array required');
      if (!ctx.lost) {
        var id = resourceId(ctx, vao, 'vertexArray', true);
        send(ctx, 'delete', 'vertexArray', id);
        delete ctx.queryWrappers[id];
      }
    };
    WebGL2RenderingContext.prototype.isVertexArray = function(vao) {
      var ctx = vertexArrayContext(this);
      if (!arguments.length) throw new TypeError('Vertex array required');
      return !ctx.lost && send(ctx, 'isObject', 'vertexArray', resourceId(ctx, vao, 'vertexArray', true)) === '1';
    };
    P.vertexAttribPointer = function(index, size, type, normalized, stride, offset) {
      send(contextState(this), 'vertexAttribPointer', u32(index), i32(size), u32(type), +!!normalized, i32(stride), number(offset));
    };
  }
