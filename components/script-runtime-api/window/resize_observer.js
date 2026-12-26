(function() {
  'use strict';
  var idl = globalThis.__webIdl, core = globalThis.__eventCore, apply = Reflect.apply;
  var measure = globalThis.__resizeBox, report = globalThis.__reportListenerException;
  delete globalThis.__resizeBox;
  var Rect = DOMRectReadOnly, freeze = Object.freeze, create = Object.create, page = globalThis;
  var BOXES = ['border-box', 'content-box', 'device-pixel-content-box'];
  var slots = new WeakMap(), watching = [], made = 0, pass = null;

  function slotOf(object, Interface) {
    var slot = idl.isObject(object) ? slots.get(object) : undefined;
    if (!slot || slot.Interface !== Interface) idl.misused();
    return slot;
  }
  function target(value, name) {
    if (!(value instanceof Element)) throw new TypeError(name + ' needs an element');
    return value;
  }
  function measured(element) {
    var n = measure(element.__ref).split(',').map(Number), turned = n[1] === 1;
    function size(width, height) { return turned ? [height, width] : [width, height]; }
    return {
      depth: n[0], left: n[2], top: n[3], width: n[4], height: n[5],
      'content-box': size(n[4], n[5]), 'border-box': size(n[6], n[7]),
      'device-pixel-content-box': size(n[8], n[9])
    };
  }

  class ResizeObserverSize {
    constructor() { idl.illegal(); }
    get inlineSize() { return slotOf(this, ResizeObserverSize).size[0]; }
    get blockSize() { return slotOf(this, ResizeObserverSize).size[1]; }
  }
  class ResizeObserverEntry {
    constructor() { idl.illegal(); }
    get target() { return slotOf(this, ResizeObserverEntry).target; }
    get contentRect() { return slotOf(this, ResizeObserverEntry).rect; }
    get borderBoxSize() { return slotOf(this, ResizeObserverEntry).border; }
    get contentBoxSize() { return slotOf(this, ResizeObserverEntry).content; }
    get devicePixelContentBoxSize() { return slotOf(this, ResizeObserverEntry).device; }
  }
  class ResizeObserver {
    constructor(callback) {
      idl.needArguments(arguments, 1, 'ResizeObserver');
      if (typeof callback !== 'function') throw new TypeError('The callback is not a function');
      slots.set(this, { Interface: ResizeObserver, callback: callback, order: made++, watched: [] });
    }
    observe(element, options = undefined) {
      var slot = slotOf(this, ResizeObserver);
      idl.needArguments(arguments, 1, 'observe');
      target(element, 'observe');
      options = idl.dictionary(options, 'observe');
      var box = options && options.box !== undefined ? idl.text(options.box) : 'content-box';
      if (BOXES.indexOf(box) < 0) throw new TypeError(box + ' is not a box');
      forget(slot, element);
      slot.watched.push({ target: element, box: box, last: [0, 0] });
      if (watching.indexOf(this) >= 0) return;
      var at = watching.length;
      while (at > 0 && slots.get(watching[at - 1]).order > slot.order) at--;
      watching.splice(at, 0, this);
    }
    unobserve(element) {
      var slot = slotOf(this, ResizeObserver);
      idl.needArguments(arguments, 1, 'unobserve');
      forget(slot, target(element, 'unobserve'));
      rest(this, slot);
    }
    disconnect() {
      var slot = slotOf(this, ResizeObserver);
      slot.watched = [];
      rest(this, slot);
    }
  }
  function forget(slot, element) {
    slot.watched = slot.watched.filter(function(one) { return one.target !== element; });
  }
  function rest(observer, slot) {
    var at = watching.indexOf(observer);
    if (at >= 0 && !slot.watched.length) watching.splice(at, 1);
  }

  function sizeList(size) {
    var object = create(ResizeObserverSize.prototype);
    slots.set(object, { Interface: ResizeObserverSize, size: size });
    return freeze([object]);
  }
  function entryFor(active) {
    var entry = create(ResizeObserverEntry.prototype), now = active.now;
    active.watched.last = now[active.watched.box];
    slots.set(entry, {
      Interface: ResizeObserverEntry, target: active.watched.target,
      rect: new Rect(now.left, now.top, now.width, now.height),
      border: sizeList(now['border-box']), content: sizeList(now['content-box']),
      device: sizeList(now['device-pixel-content-box'])
    });
    return entry;
  }
  function gather(depth) {
    var next = { queue: [], shallowest: Infinity, skipped: false };
    watching.forEach(function(observer) {
      var active = [];
      slots.get(observer).watched.forEach(function(watched) {
        var now = measured(watched.target), size = now[watched.box];
        if (size[0] === watched.last[0] && size[1] === watched.last[1]) return;
        if (now.depth <= depth) { next.skipped = true; return; }
        active.push({ watched: watched, now: now });
        next.shallowest = Math.min(next.shallowest, now.depth);
      });
      if (active.length) next.queue.push({ observer: observer, active: active });
    });
    return next;
  }
  globalThis.__resizeStep = function() {
    if (pass === null) {
      if (!watching.length) return 0;
      pass = gather(0);
    } else if (!pass.queue.length) {
      pass = gather(pass.shallowest);
    }
    if (!pass.queue.length) {
      var skipped = pass.skipped;
      pass = null;
      if (skipped) {
        core.fire(page, 'ErrorEvent', 'error', { __proto__: null,
          message: 'ResizeObserver loop completed with undelivered notifications.', error: undefined });
      }
      return 0;
    }
    var due = pass.queue.shift(), callback = slots.get(due.observer).callback;
    try { apply(callback, due.observer, [due.active.map(entryFor), due.observer]); }
    catch (error) { report(error); }
    return 1;
  };
  [ResizeObserverSize, ResizeObserverEntry, ResizeObserver].forEach(idl.expose);
})();
