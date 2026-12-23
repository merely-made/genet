(function() {
  'use strict';
  var apply = Reflect.apply, slice = String.prototype.slice;
  var Failure = TypeError;
  var step = globalThis.__moduleStep;
  var resolveModule = globalThis.__moduleResolve;
  var queue = globalThis.__queueTask;
  var eventTask = globalThis.__agentTimers.eventTask;
  var scriptFailed = globalThis.__dispatchScriptLoadError;
  delete globalThis.__moduleResolve;
  globalThis.__moduleTask = function(id) {
    queue(function() { step(id); });
  };
  globalThis.__queueScriptError = function(node) {
    queue(function() { eventTask(function() { scriptFailed(node); }); });
  };
  globalThis.__importMetaResolve = function(origin) {
    return {
      resolve(specifier) {
        var answer = resolveModule(origin, `${specifier}`);
        if (answer[0] === '!') throw new Failure(apply(slice, answer, [1]));
        return answer;
      }
    }.resolve;
  };
})();
