(function () {
  var Core = globalThis.__streamsFetch.core;
  var decodeUtf8 = __decode_utf8, binaryText = __binary_text, utf8Length = __utf8_length, writeUtf8 = __write_utf8;
  var encodeBase64 = __encode_base64, decodeBase64 = __decode_base64;
  var wellFormed = String.prototype.toWellFormed;
  ['__decode_utf8', '__binary_text', '__utf8_length', '__write_utf8', '__encode_base64', '__decode_base64']
    .forEach(function (name) { delete globalThis[name]; });
  function toText(value) {
    if (typeof value === 'symbol') throw new Core.TypeError('Cannot convert a Symbol to a string');
    return Core.String(value);
  }
  Core.scalarText = function (value) { return Core.call(wellFormed, toText(value), []); };
  Core.encodeText = function (value) {
    var text = Core.scalarText(value), bytes = new Core.Uint8Array(Core.Number(utf8Length(text)));
    writeUtf8(text, bytes);
    return bytes;
  };
  Core.decodeText = function (bytes) { return decodeUtf8(bytes, false); };
  Core.decodeFormText = function (bytes) { return decodeUtf8(bytes, true); };
  Core.binaryText = function (bytes) { return binaryText(bytes); };
  function convert(native, name, args) {
    if (args.length < 1) throw new Core.TypeError(name + ' requires an argument');
    var result = native(toText(args[0]));
    if (result === null) throw new DOMException('The string cannot be converted by ' + name + '.', 'InvalidCharacterError');
    return result;
  }
  var operations = {
    btoa(data) { return convert(encodeBase64, 'btoa', arguments); },
    atob(data) { return convert(decodeBase64, 'atob', arguments); }
  };
  globalThis.btoa = operations.btoa;
  globalThis.atob = operations.atob;
})();
