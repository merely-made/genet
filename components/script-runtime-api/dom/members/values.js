
  var inputNumber = kit.inputNumber, dateValue = Date.prototype.getTime;

  function inputAnswer(input, op, argument) {
    var answer = inputNumber(htmlRef(input, ['input']), op, argument === undefined ? '' : argument);
    return answer === 'none' ? undefined : answer;
  }
  function step(input, count) {
    if (inputAnswer(input, 'step', String(count | 0)) === undefined) badState('This input has no steps');
  }
  define('HTMLInputElement', {
    get list() { return wrap(inputNumber(htmlRef(this, ['input']), 'list', '')); },
    get valueAsNumber() {
      var number = inputAnswer(this, 'number');
      return number === undefined ? NaN : Number(number);
    },
    set valueAsNumber(value) {
      value = Number(value);
      htmlRef(this, ['input']);
      if (value === Infinity || value === -Infinity) throw new TypeError('The number must be finite');
      if (inputAnswer(this, 'setNumber', String(value)) === undefined) badState('This input has no number');
    },
    get valueAsDate() {
      var time = inputAnswer(this, 'date');
      return time === undefined || time === 'NaN' ? null : new Date(Number(time));
    },
    set valueAsDate(value) {
      htmlRef(this, ['input']);
      if (value === undefined) value = null;
      var time = value === null ? NaN : kit.apply(dateValue, value, []);
      if (inputAnswer(this, 'setDate', String(time)) === undefined) badState('This input has no date');
    },
    stepUp(count = 1) { step(this, count); },
    stepDown(count = 1) { step(this, -(count | 0)); }
  });

  var outputDefaults = new WeakMap();
  function setText(node, value) { node.textContent = value; }
  define('HTMLOutputElement', {
    get type() { htmlRef(this, ['output']); return 'output'; },
    get defaultValue() {
      htmlRef(this, ['output']);
      var kept = get(outputDefaults, this);
      return kept === undefined ? this.textContent : kept;
    },
    set defaultValue(value) {
      htmlRef(this, ['output']);
      value = text(value);
      if (get(outputDefaults, this) === undefined) setText(this, value);
      else set(outputDefaults, this, value);
    },
    get value() { htmlRef(this, ['output']); return this.textContent; },
    set value(value) {
      htmlRef(this, ['output']);
      value = text(value);
      set(outputDefaults, this, this.defaultValue);
      setText(this, value);
    }
  });
  kit.resets.output = function(output) {
    var kept = get(outputDefaults, output);
    if (kept === undefined) return;
    outputDefaults.delete(output);
    setText(output, kept);
  };

  function progressNumber(ref, name) {
    var written = /^[ \t\n\f\r]*([+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)/.exec(attributeOf(ref, '', name) || '');
    var number = written ? Number(written[1]) : NaN;
    return isFinite(number) ? number : null;
  }
  define('HTMLProgressElement', {
    get value() {
      var ref = htmlRef(this, ['progress']);
      return Math.min(Math.max(progressNumber(ref, 'value') || 0, 0), this.max);
    },
    set value(value) {
      htmlRef(this, ['progress']);
      value = Number(value);
      if (!isFinite(value)) throw new TypeError('The number must be finite');
      kit.setAttribute(this, 'value', String(value));
    },
    get position() {
      var ref = htmlRef(this, ['progress']);
      return attributeOf(ref, '', 'value') === null ? -1 : this.value / this.max;
    }
  });
  define('HTMLObjectElement', {
    get contentDocument() { htmlRef(this, ['object']); return null; },
    get contentWindow() { htmlRef(this, ['object']); return null; },
    getSVGDocument() { htmlRef(this, ['object']); return null; }
  });
  define('HTMLEmbedElement', { getSVGDocument() { htmlRef(this, ['embed']); return null; } });
  define('HTMLIFrameElement', {
    getSVGDocument() {
      htmlRef(this, ['iframe']);
      var inside = this.contentDocument;
      return inside && inside.contentType === 'image/svg+xml' ? inside : null;
    }
  });
  define('HTMLMapElement', {
    get areas() {
      htmlRef(this, ['map']);
      return mapAreas(this);
    }
  });
  var mapAreas = once(function(map) { return kit.liveByTagName(map, 'area'); });
  Object.defineProperties(HTMLImageElement.prototype, {
    x: { configurable: true, enumerable: true, get: function() { htmlRef(this, ['img']); return imagePlace(this, 'offsetLeft', 'clientLeft'); } },
    y: { configurable: true, enumerable: true, get: function() { htmlRef(this, ['img']); return imagePlace(this, 'offsetTop', 'clientTop'); } }
  });
  function imagePlace(image, offset, border) {
    var place = image[offset], body = image.ownerDocument.body;
    for (var outer = image.offsetParent; outer && outer !== body; outer = outer.offsetParent) {
      place += outer[offset] + outer[border];
    }
    return place;
  }
