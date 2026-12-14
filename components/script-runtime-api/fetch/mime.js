// The XHR MIME parser is also used when FileReader completes an asynchronous
// read. Capture the intrinsics now: parsing a Blob type must not call authors.
var parseMime = (function () {
  'use strict';
  var lower = String.prototype.toLowerCase, slice = String.prototype.slice;
  var indexOf = String.prototype.indexOf, exec = RegExp.prototype.exec;
  var call = Core.call;
  function space(c) { return c === ' ' || c === '\t' || c === '\n' || c === '\r'; }
  function trimRight(s, start, end) {
    while (end > start && space(s[end - 1])) --end;
    return call(slice, s, [start, end]);
  }
  // MIME Sniffing keeps the first valid charset parameter. A quoted empty
  // value is present; an unquoted empty value is skipped.
  function mimeCharset(s, semi) {
    while (semi >= 0) {
      var start = semi + 1;
      while (start < s.length && space(s[start])) ++start;
      var i = start;
      while (i < s.length && s[i] !== ';' && s[i] !== '=') ++i;
      if (i === s.length) break;
      if (s[i] !== '=') {
        semi = i;
        continue;
      }
      var name = call(lower, call(slice, s, [start, i]), []);
      ++i;
      var value;
      if (i < s.length && s[i] === '"') {
        value = '';
        ++i;
        while (i < s.length) {
          var ch = s[i++];
          if (ch === '"') break;
          if (ch === '\\' && i < s.length) ch = s[i++];
          value += ch;
        }
        semi = call(indexOf, s, [';', i]);
      } else {
        semi = call(indexOf, s, [';', i]);
        value = trimRight(s, i, semi < 0 ? s.length : semi);
        if (!value) continue;
      }
      if (name === 'charset' && !call(exec, /[^\t\x20-\x7e\x80-\xff]/, [value])) {
        return call(lower, value, []);
      }
    }
    return null;
  }
  return function parseMime(input) {
    var s = Core.String(input), start = 0;
    while (start < s.length && space(s[start])) ++start;
    var semi = call(indexOf, s, [';', start]);
    var essence = trimRight(s, start, semi < 0 ? s.length : semi);
    if (!call(exec, /^[!#$%&'*+\-.^_\x60|~0-9A-Za-z]+\/[!#$%&'*+\-.^_\x60|~0-9A-Za-z]+$/, [essence])) return null;
    return { essence: call(lower, essence, []), charset: mimeCharset(s, semi) };
  };
})();
FormOps.parseMime = parseMime;
