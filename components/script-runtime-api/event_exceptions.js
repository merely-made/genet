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
  function errorText(ex) {
    return (ex && ex.message !== undefined) ? reportString(ex.message) : reportString(ex);
  }
  function scriptErrorText(ex) {
    try { return reportString(ex); } catch (ignored) { return errorText(ex); }
  }
  function reportException(ex, filename, label, text, muted) {
    var msg = text === undefined ? errorText(ex) : text;
    if (!reporting) {
      reporting = true;
      try {
        var ev = new Event('error', { cancelable: true });
        trustApply(trustSet, uaEventTrust, [ev, true]);
        ev.message = muted ? 'Script error.' : msg;
        ev.error = muted ? null : ex;
        ev.filename = muted ? '' : filename || '';
        ev.lineno = 0;
        ev.colno = 0;
        var notCanceled = dispatchTo(globalThis, undefined, ev, '', false);
        if (notCanceled && workerErrorSink) {
          workerErrorSink(msg, ev.filename, ev.lineno, ev.colno);
        }
      } catch (ignored) {
      }
      reporting = false;
    }
    if (reportConsole) {
      trustApply(reportConsole, undefined, [label + msg]);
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
})();
