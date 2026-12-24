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
  function reportException(ex, filename, label) {
    var msg = (ex && ex.message !== undefined) ? reportString(ex.message) : reportString(ex);
    if (!reporting) {
      reporting = true;
      try {
        var ev = new Event('error', { cancelable: true });
        trustApply(trustSet, uaEventTrust, [ev, true]);
        ev.message = msg;
        ev.error = ex;
        ev.filename = filename || '';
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
  globalThis.__scriptErrorReporter = function(filename) {
    return function(ex) {
      scriptThrew();
      reportException(ex, filename, 'Uncaught: ');
    };
  };
  globalThis.__agentTimers.reportException = globalThis.__reportListenerException;
})();
