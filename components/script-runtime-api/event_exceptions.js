// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

  // The end of event_target.js's closure: reporting a callback's exception.

  // "Report the exception" (HTML): fire an ErrorEvent-shaped `error` event at
  // the global, then fall back to the console. This is what a listener's
  // exception does instead of propagating out of dispatchEvent — and it is how
  // testharness.js notices: it does `addEventListener("error", …)` and reads
  // `message` / `error` / `filename` / `lineno` / `colno` to fail the running
  // test. Guard against recursion: a throwing error-listener must not re-enter.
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
        // A dedicated worker's unhandled error is also reported to its owner:
        // the sink is installed only by the worker scope.
        if (notCanceled && workerErrorSink) {
          workerErrorSink(msg, ev.filename, ev.lineno, ev.colno);
        }
      } catch (ignored) {
        // An error handler that itself threw: fall through to the console.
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
  // The timer/frame callback has returned. Its microtasks precede reporting;
  // the ensuing error event is itself a UA dispatch, not a script redispatch.
  globalThis.__reportTaskException = function(ex) {
    eventTask(function() { reportException(ex, '', 'Uncaught (in listener): '); }, 'checkpoint');
  };
  globalThis.__reportScriptException = function(message, filename) {
    reportException(new reportError(reportString(message)), reportString(filename || ''), 'Uncaught: ');
  };
  // The agent queue can report callback exceptions without consulting a public
  // global that an authored page may replace.
  globalThis.__agentTimers.reportException = globalThis.__reportListenerException;
})();
