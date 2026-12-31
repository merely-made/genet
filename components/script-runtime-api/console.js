(function() {
  'use strict';
  var writeLine = globalThis.__consoleLine;
  delete globalThis.__consoleLine;
  var toText = String, parseWhole = parseInt, parseReal = parseFloat, now = Date.now;
  var ownProperty = Object.getOwnPropertyDescriptor, ownKeys = Reflect.ownKeys, above = Object.getPrototypeOf;
  var apply = Reflect.apply, isArray = Array.isArray, isView = ArrayBuffer.isView;
  var tagOf = Object.prototype.toString, quote = JSON.stringify, sliceText = String.prototype.slice;
  var readDate = Date.prototype.toISOString, readPattern = RegExp.prototype.toString;
  var eachEntry = Map.prototype.forEach, eachMember = Set.prototype.forEach;
  var sizeOfMap = ownProperty(Map.prototype, 'size').get, sizeOfSet = ownProperty(Set.prototype, 'size').get;
  var viewLength = ownProperty(above(Uint8Array.prototype), 'length').get;
  var TraceError = Error, needed = globalThis.TypeError;
  var ITEMS = 100, DEPTH = 3, BUDGET = 1000;
  var groups = 0, counts = { __proto__: null }, timers = { __proto__: null };

  function tryTo(read) {
    try { return read(); } catch (ignored) { return undefined; }
  }
  function ownValue(object, key) {
    var found = ownProperty(object, key);
    return found && 'value' in found ? found.value : undefined;
  }
  function inheritedValue(object, key) {
    for (var at = object; at; at = above(at)) {
      var found = ownProperty(at, key);
      if (found) return 'value' in found ? found.value : undefined;
    }
    return undefined;
  }
  function className(object) {
    var prototype = above(object), maker = prototype && inheritedValue(prototype, 'constructor');
    var name = typeof maker === 'function' ? ownValue(maker, 'name') : undefined;
    return typeof name === 'string' ? name : '';
  }

  function list(open, close, count, state, write) {
    var out = open, shown = 0;
    for (var i = 0; i < count && shown < ITEMS && state.left > 0; i++) {
      state.left--;
      out += (shown++ ? ', ' : '') + write(i);
    }
    if (shown < count) out += (shown ? ', ' : '') + '… ' + (count - shown) + ' more';
    return out + close;
  }
  function describeKey(key) {
    if (typeof key === 'symbol') return '[' + toText(key) + ']';
    return /^[A-Za-z_$][\w$]*$/.test(key) ? key : quote(key);
  }
  function describeProperty(object, key, state) {
    var found = ownProperty(object, key);
    if (!found) return 'undefined';
    if ('value' in found) return describe(found.value, state);
    return found.get ? '[Getter]' : '[Setter]';
  }
  function describeError(error) {
    var name = inheritedValue(error, 'name'), message = inheritedValue(error, 'message');
    var stack = inheritedValue(error, 'stack');
    var head = toText(name === undefined ? 'Error' : name) + (message ? ': ' + toText(message) : '');
    if (typeof stack !== 'string' || !stack) return head;
    return stack.indexOf(head) === 0 ? stack : head + '\n' + stack;
  }
  function describeObject(object, state) {
    var tag = apply(sliceText, apply(tagOf, object, []), [8, -1]), name = className(object);
    if (typeof object === 'function') {
      var made = ownProperty(object, 'prototype'), isClass = !!made && made.writable === false;
      return (isClass ? 'class ' : 'function ') + (ownValue(object, 'name') || '(anonymous)');
    }
    if (tag === 'Error' || object instanceof TraceError) return describeError(object);
    if (tag === 'DOMException') return toText(object);
    if (tag === 'Date') {
      var date = tryTo(function() { return apply(readDate, object, []); });
      if (date) return date;
    }
    if (tag === 'RegExp') {
      var pattern = tryTo(function() { return apply(readPattern, object, []); });
      if (pattern) return pattern;
    }
    if (state.above.indexOf(object) >= 0) return '[Circular]';
    if (state.above.length >= DEPTH) return isArray(object) ? '[…]' : (name && name !== 'Object' ? name + ' ' : '') + '{…}';
    state.above.push(object);
    try {
      return describeInside(object, tag, name, state);
    } finally {
      state.above.pop();
    }
  }
  function describeInside(object, tag, name, state) {
    if (isArray(object)) {
      return list('[', ']', object.length, state, function(i) { return describeProperty(object, i, state); });
    }
    if (isView(object) && tag !== 'DataView') {
      var length = apply(viewLength, object, []);
      return list(tag + '(' + length + ') [', ']', length, state, function(i) { return toText(object[i]); });
    }
    var parts = [], size;
    if (tag === 'Map' && (size = tryTo(function() { return apply(sizeOfMap, object, []); })) !== undefined) {
      apply(eachEntry, object, [function(value, key) {
        if (parts.length < ITEMS) parts.push(describe(key, state) + ' => ' + describe(value, state));
      }]);
      return list('Map(' + size + ') {', '}', size, state, function(i) { return parts[i]; });
    }
    if (tag === 'Set' && (size = tryTo(function() { return apply(sizeOfSet, object, []); })) !== undefined) {
      apply(eachMember, object, [function(value) {
        if (parts.length < ITEMS) parts.push(describe(value, state));
      }]);
      return list('Set(' + size + ') {', '}', size, state, function(i) { return parts[i]; });
    }
    if (tag !== 'Object' && tag !== 'Arguments') return '[object ' + tag + ']';
    var keys = [], all = ownKeys(object);
    for (var i = 0; i < all.length; i++) {
      var found = ownProperty(object, all[i]);
      if (found && found.enumerable) keys.push(all[i]);
    }
    return list((name && name !== 'Object' ? name + ' ' : '') + '{', '}', keys.length, state, function(at) {
      return describeKey(keys[at]) + ': ' + describeProperty(object, keys[at], state);
    });
  }
  function describe(value, state) {
    switch (typeof value) {
      case 'string': return quote(value);
      case 'bigint': return toText(value) + 'n';
      case 'object': case 'function':
        if (value === null) return 'null';
        try { return describeObject(value, state); } catch (ignored) { return '[object]'; }
      case 'number': return value === 0 && 1 / value < 0 ? '-0' : toText(value);
      default: return toText(value);
    }
  }
  function show(value) {
    return typeof value === 'string' ? value : describe(value, { left: BUDGET, above: [] });
  }

  function convert(kind, value) {
    switch (kind) {
      case 's': return typeof value === 'object' && value !== null ? show(value) : toText(value);
      case 'd': case 'i':
        if (typeof value === 'bigint') return toText(value) + 'n';
        return typeof value === 'symbol' ? 'NaN' : toText(parseWhole(value, 10));
      case 'f': return typeof value === 'symbol' ? 'NaN' : toText(parseReal(value));
      case 'c': return '';
      default: return describe(value, { left: BUDGET, above: [] });
    }
  }
  function format(given, from) {
    var out = '', at = from + 1, first = given[from];
    if (typeof first === 'string' && given.length > at && first.indexOf('%') >= 0) {
      for (var i = 0; i < first.length; i++) {
        var kind = first[i] === '%' ? first[i + 1] : undefined;
        if (kind === '%') { out += '%'; i++; continue; }
        if (kind === undefined || 'sdifoOc'.indexOf(kind) < 0 || at >= given.length) { out += first[i]; continue; }
        out += convert(kind, given[at++]);
        i++;
      }
    } else if (given.length > from) {
      out = show(first);
    }
    for (; at < given.length; at++) out += ' ' + show(given[at]);
    return out;
  }
  function print(text) {
    for (var i = 0; i < groups && i < 20; i++) text = '  ' + text;
    writeLine(text);
  }
  function printAll(given) {
    if (given.length) print(format(given, 0));
  }
  function labelOf(given) {
    return given.length && given[0] !== undefined ? `${given[0]}` : 'default';
  }
  function elapsed(label) { return label + ': ' + (now() - timers[label]) + ' ms'; }

  function tableRows(data, wanted) {
    var rows = [], columns = [], hasValues = false, keys = ownKeys(data);
    for (var i = 0; i < keys.length && rows.length < ITEMS; i++) {
      var found = ownProperty(data, keys[i]);
      if (!found || !found.enumerable) continue;
      var cells = { __proto__: null }, value = 'value' in found ? found.value : undefined;
      if (typeof value === 'object' && value !== null) {
        var names = wanted || ownKeys(value);
        for (var j = 0; j < names.length && j < ITEMS; j++) {
          var cell = ownProperty(value, names[j]);
          if (!wanted && !(cell && cell.enumerable)) continue;
          if (columns.indexOf(names[j]) < 0) columns.push(names[j]);
          if (cell) cells[names[j]] = describeProperty(value, names[j], { left: ITEMS, above: [] });
        }
      } else {
        hasValues = true;
        cells['\0'] = show(value);
      }
      rows.push([toText(keys[i]), cells]);
    }
    var lines = [['(index)'].concat(columns.map(toText), hasValues ? ['Values'] : [])];
    rows.forEach(function(row) {
      var line = [row[0]];
      columns.concat(hasValues ? ['\0'] : []).forEach(function(name) { line.push(row[1][name] || ''); });
      lines.push(line);
    });
    return lines;
  }
  function drawTable(lines) {
    var widths = lines[0].map(function(_, at) {
      return lines.reduce(function(most, line) { return Math.max(most, line[at].length); }, 0);
    });
    return lines.map(function(line) {
      return line.map(function(cell, at) { return cell.padEnd(widths[at]); }).join(' | ').trimEnd();
    }).join('\n');
  }

  var members = {
    assert() {
      if (arguments[0]) return;
      var text = arguments.length > 1 ? format(arguments, 1) : '';
      print('Assertion failed' + (text ? ': ' + text : ''));
    },
    clear() { groups = 0; },
    count() {
      var label = labelOf(arguments);
      counts[label] = (counts[label] || 0) + 1;
      print(label + ': ' + counts[label]);
    },
    countReset() {
      var label = labelOf(arguments);
      if (counts[label]) counts[label] = 0;
      else print("Count for '" + label + "' does not exist");
    },
    debug() { printAll(arguments); },
    dir() { print(describe(arguments[0], { left: BUDGET, above: [] })); },
    dirxml() { printAll(arguments); },
    error() { printAll(arguments); },
    group() { print(format(arguments, 0)); groups++; },
    groupCollapsed() { print(format(arguments, 0)); groups++; },
    groupEnd() { if (groups) groups--; },
    info() { printAll(arguments); },
    log() { printAll(arguments); },
    table() {
      var data = arguments[0], wanted = arguments[1];
      if (wanted !== undefined) {
        if (typeof wanted !== 'object' || wanted === null) throw new needed('table: the columns must be a sequence');
        wanted = Array.from(wanted, function(name) { return `${name}`; });
      }
      if (typeof data !== 'object' || data === null) return printAll(arguments.length ? [data] : []);
      var lines = tryTo(function() { return tableRows(data, wanted); });
      print(lines ? drawTable(lines) : show(data));
    },
    time() {
      var label = labelOf(arguments);
      if (label in timers) print("Timer '" + label + "' already exists");
      else timers[label] = now();
    },
    timeEnd() {
      var label = labelOf(arguments);
      if (!(label in timers)) return print("Timer '" + label + "' does not exist");
      print(elapsed(label));
      delete timers[label];
    },
    timeLog() {
      var label = labelOf(arguments);
      if (!(label in timers)) return print("Timer '" + label + "' does not exist");
      var text = elapsed(label);
      for (var i = 1; i < arguments.length; i++) text += ' ' + show(arguments[i]);
      print(text);
    },
    trace() {
      var stack = tryTo(function() { return new TraceError().stack; });
      print('Trace' + (arguments.length ? ': ' + format(arguments, 0) : '') + (stack ? '\n' + stack : ''));
    },
    warn() { printAll(arguments); }
  };
  var console = Object.create(Object.create(Object.prototype));
  Object.defineProperties(console, Object.getOwnPropertyDescriptors(members));
  Object.defineProperty(console, Symbol.toStringTag, { value: 'console', configurable: true });
  Object.defineProperty(globalThis, 'console', { value: console, writable: true, configurable: true });
})();
