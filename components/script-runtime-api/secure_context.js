(function() {
  'use strict';
  var idl = globalThis.__webIdl, isSecure = globalThis.__isSecure() === '1', members = [];
  Reflect.deleteProperty(globalThis, '__isSecure');
  var define = Object.defineProperty, describe = Object.getOwnPropertyDescriptor;
  var each = idl.uncurry(Array.prototype.forEach), push = idl.uncurry(Array.prototype.push);

  function show(member) {
    if (isSecure) define(member.object, member.name, member.descriptor);
    else Reflect.deleteProperty(member.object, member.name);
  }
  idl.secureOnly = function(object, name) {
    var member = { object: object, name: name, descriptor: describe(object, name) };
    push(members, member);
    show(member);
  };
  globalThis.__secureExposure = function(flag) {
    isSecure = flag === '1';
    each(members, show);
    return flag;
  };
})();
