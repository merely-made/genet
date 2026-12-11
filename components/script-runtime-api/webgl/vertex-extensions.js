// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  // OES's LegacyNoInterfaceObject has a distinct Web IDL brand, not
  // the core WebGL 2 constructor or a script-visible global.
  function WebGLVertexArrayObjectOES() { throw new TypeError('Illegal constructor'); }
  define(WebGLVertexArrayObjectOES.prototype, Symbol.toStringTag, {
    configurable: true, value: 'WebGLVertexArrayObjectOES'
  });
  queryConstructors.vertexArrayOES = WebGLVertexArrayObjectOES;

  var oesVertexOwners = agent.webglOesVertexOwners || (agent.webglOesVertexOwners = new W());
  var angleOwners = agent.webglAngleOwners || (agent.webglAngleOwners = new W());
  function vertexExtensionOwner(owners, receiver) {
    var owner = get(owners, receiver);
    if (!owner || !owner.context.life.live) throw new TypeError('Invalid WebGL extension receiver');
    return owner;
  }
  function vertexExtensionContext(owners, receiver, argc, required) {
    var owner = vertexExtensionOwner(owners, receiver), ctx = owner.context;
    if (argc < required) throw new TypeError('Not enough WebGL extension arguments');
    return !ctx.lost && ctx.generation === owner.generation ? ctx : null;
  }
  var oesVertexMethods = {
    createVertexArrayOES: function createVertexArrayOES() {
      var owner = vertexExtensionOwner(oesVertexOwners, this), ctx = owner.context;
      if (ctx.lost) return makeResource(ctx, WebGLVertexArrayObjectOES, 'vertexArrayOES', '0');
      if (ctx.generation !== owner.generation) return null;
      return ctx.wrapQueryResult(ctx, 'vertexArrayOES', send(ctx, 'createVertexArray'));
    },
    bindVertexArrayOES: function bindVertexArrayOES(vao) {
      var ctx = vertexExtensionContext(oesVertexOwners, this, arguments.length, 1);
      if (ctx) send(ctx, 'bindVertexArray', resourceId(ctx, vao, 'vertexArrayOES', true));
    },
    deleteVertexArrayOES: function deleteVertexArrayOES(vao) {
      var ctx = vertexExtensionContext(oesVertexOwners, this, arguments.length, 1);
      if (ctx) send(ctx, 'delete', 'vertexArray', resourceId(ctx, vao, 'vertexArrayOES', true));
    },
    isVertexArrayOES: function isVertexArrayOES(vao) {
      var ctx = vertexExtensionContext(oesVertexOwners, this, arguments.length, 1);
      return !!ctx && send(ctx, 'isObject', 'vertexArray', resourceId(ctx, vao, 'vertexArrayOES', true)) === '1';
    }
  };
  var angleMethods = {
    drawArraysInstancedANGLE: function drawArraysInstancedANGLE(mode, first, count, instances) {
      var ctx = vertexExtensionContext(angleOwners, this, arguments.length, 4);
      if (ctx) send(ctx, 'drawArraysInstanced', u32(mode), i32(first), i32(count), i32(instances));
    },
    drawElementsInstancedANGLE: function drawElementsInstancedANGLE(mode, count, type, offset, instances) {
      var ctx = vertexExtensionContext(angleOwners, this, arguments.length, 5);
      if (ctx) send(ctx, 'drawElementsInstanced', u32(mode), i32(count), u32(type), number(offset), i32(instances));
    },
    vertexAttribDivisorANGLE: function vertexAttribDivisorANGLE(index, divisor) {
      var ctx = vertexExtensionContext(angleOwners, this, arguments.length, 2);
      if (ctx) send(ctx, 'vertexAttribDivisor', u32(index), u32(divisor));
    }
  };
  define(oesVertexMethods, Symbol.toStringTag, { configurable: true, value: 'OES_vertex_array_object' });
  define(angleMethods, Symbol.toStringTag, { configurable: true, value: 'ANGLE_instanced_arrays' });
  function makeVertexExtension(ctx, name) {
    var prototype, owners;
    if (name === 'OES_vertex_array_object') {
      prototype = oesVertexMethods;
      owners = oesVertexOwners;
    } else if (name === 'ANGLE_instanced_arrays') {
      prototype = angleMethods;
      owners = angleOwners;
    } else return null;
    var extension = create(prototype);
    set(owners, extension, { context: ctx, generation: ctx.generation });
    return extension;
  }
