  var reporting = false;
  var reportString = String, reportError = Error;
  var reportConsole = globalThis.console && globalThis.console.error;
  var workerErrorSink = null;
  Object.defineProperty(globalThis, '__setWorkerErrorSink', {
    configurable: true, writable: true, enumerable: false,
    value: function(sink) {
      workerErrorSink = sink;
      delete globalThis.__setWorkerErrorSink;
    }
  });
  var describe = Object.getOwnPropertyDescriptor, above = Object.getPrototypeOf;
  function errorText(ex) {
    if (ex === null || typeof ex !== 'object' && typeof ex !== 'function') return reportString(ex);
    var own = describe(ex, 'message');
    for (var at = above(ex); !own && at; at = above(at)) {
      if (describe(at, 'message')) return reportString(ex.message);
    }
    return own && 'value' in own ? reportString(own.value) : reportString(ex);
  }
  function scriptErrorText(ex) {
    try { return reportString(ex); } catch (ignored) { return errorText(ex); }
  }
  function reportException(ex, filename, label, text, muted) {
    var msg = text === undefined ? errorText(ex) : text, notCanceled = true;
    if (!reporting) {
      reporting = true;
      try {
        var details = { __proto__: null, cancelable: true, message: muted ? 'Script error.' : msg,
          filename: muted ? '' : filename || '', error: muted ? null : ex };
        var ev = eventCore.make('ErrorEvent', 'error', details);
        notCanceled = dispatchTo(globalThis, undefined, ev, '', false);
        if (notCanceled && workerErrorSink) workerErrorSink(msg, details.filename, 0, 0);
      } catch (ignored) {
      }
      reporting = false;
    }
    if (notCanceled && reportConsole) {
      evApply(reportConsole, undefined, [label + msg]);
    }
  }
  globalThis.__reportListenerException = function(ex) {
    reportException(ex, '', 'Uncaught (in listener): ');
  };
  globalThis.__reportTaskException = function(ex) {
    eventTask(function() { reportException(ex, '', 'Uncaught (in listener): '); }, 'checkpoint');
  };
  globalThis.__reportScriptException = function(message, filename) {
    reportException(new reportError(reportString(message)), reportString(filename || ''), 'Uncaught: ');
  };
  var scriptThrew = globalThis.__scriptThrew;
  delete globalThis.__scriptThrew;
  globalThis.__scriptErrorReporter = function(filename, muted) {
    return function(ex) {
      scriptThrew();
      reportException(ex, filename, 'Uncaught: ', scriptErrorText(ex), muted);
    };
  };
  globalThis.__agentTimers.reportException = globalThis.__reportListenerException;
  Object.defineProperty(globalThis, 'reportError', describe({ reportError(error) {
    if (!arguments.length) throw new TypeError('reportError needs 1 argument');
    reportException(error, '', 'Uncaught: ');
  } }, 'reportError'));
})();
