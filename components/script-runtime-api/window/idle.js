(function() {
  'use strict';
  var idl = globalThis.__webIdl, apply = Reflect.apply, define = Object.defineProperty;
  var describe = Object.getOwnPropertyDescriptor, largest = Math.max, smallest = Math.min;
  var queueTask = globalThis.__queueTask, cancelTask = globalThis.__cancelTask;
  var nextTimer = globalThis.__nextTimerDelay, framesWait = globalThis.__hasAnimationFrameCallbacks;
  var now = performance.now.bind(performance), page = globalThis;
  var LONGEST = 50, FRAME = 1000 / 60, RETRY = 1;
  var waiting = [], running = [], handles = 0, planned = false, calling = false, period = 0;
  var deadlines = new WeakMap();

  class IdleDeadline {
    constructor() { idl.illegal(); }
    get didTimeout() { return recordOf(this).late; }
    timeRemaining() {
      var record = recordOf(this), most = framesWait() ? FRAME : LONGEST;
      return record.late ? 0 : largest(0, smallest(most, endOf(record.start) - now()));
    }
  }
  idl.expose(IdleDeadline);
  function recordOf(deadline) {
    return idl.isObject(deadline) && deadlines.get(deadline) || idl.misused();
  }
  function endOf(start) {
    var end = start + LONGEST, timer = nextTimer();
    if (timer >= 0) end = smallest(end, now() + timer);
    return framesWait() ? smallest(end, start + FRAME) : end;
  }

  function plan(delay) {
    if (planned || calling || !waiting.length && !running.length) return;
    planned = true;
    queueTask(turn, delay);
  }
  function turn() {
    planned = false;
    if (nextTimer() === 0) { plan(RETRY); return; }
    if (!running.length) {
      running = waiting;
      waiting = [];
      period = now();
    } else if (now() >= endOf(period)) {
      period = now();
    }
    if (running.length) call(running.shift(), false);
    else plan(RETRY);
  }
  function call(entry, late) {
    if (entry.timer !== null) cancelTask(entry.timer);
    var deadline = Object.create(IdleDeadline.prototype);
    deadlines.set(deadline, { start: late ? 0 : period, late: late });
    calling = true;
    try { apply(entry.callback, page, [deadline]); }
    finally {
      calling = false;
      plan(running.length ? 0 : RETRY);
    }
  }
  function take(handle) {
    var lists = [waiting, running];
    for (var l = 0; l < lists.length; l++) {
      for (var i = 0; i < lists[l].length; i++) {
        if (lists[l][i].handle === handle) return lists[l].splice(i, 1)[0];
      }
    }
    return null;
  }

  var members = {
    requestIdleCallback(callback, options = undefined) {
      idl.needArguments(arguments, 1, 'requestIdleCallback');
      if (typeof callback !== 'function') throw new TypeError('The callback is not a function');
      options = idl.dictionary(options, 'requestIdleCallback');
      var timeout = options && options.timeout !== undefined ? idl.unsignedLong(options.timeout) : 0;
      var entry = { handle: ++handles, callback: callback, timer: null };
      waiting.push(entry);
      if (timeout > 0) {
        entry.timer = queueTask(function() {
          entry.timer = null;
          if (take(entry.handle)) call(entry, true);
        }, timeout);
      }
      plan(RETRY);
      return entry.handle;
    },
    cancelIdleCallback(handle) {
      idl.needArguments(arguments, 1, 'cancelIdleCallback');
      var entry = take(idl.unsignedLong(handle));
      if (entry && entry.timer !== null) cancelTask(entry.timer);
    }
  };
  Object.keys(members).forEach(function(name) { define(globalThis, name, describe(members, name)); });
})();
