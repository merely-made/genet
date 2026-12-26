
  var CAPITALS = { on: 'sentences', off: 'none', none: 'none', sentences: 'sentences', words: 'words', characters: 'characters' };
  var INPUT_MODES = ['none', 'text', 'tel', 'url', 'email', 'numeric', 'decimal', 'search'];
  var ENTER_KEYS = ['enter', 'done', 'go', 'next', 'previous', 'search', 'send'];
  var EDITABLE = ['true', 'plaintext-only', 'false'];
  var FOLLOWS_FORM = ['button', 'fieldset', 'input', 'output', 'select', 'textarea'];

  function lowered(value) {
    return value === null ? null : value.replace(/[A-Z]/g, function(letter) { return letter.toLowerCase(); });
  }

  function own(element, attribute) {
    return lowered(attributeOf(refOf(element), '', attribute));
  }

  function oneOf(words, value) { return words.indexOf(value) >= 0 ? value : null; }

  function editing(element) {
    var value = own(element, 'contenteditable');
    return value === '' ? 'true' : oneOf(EDITABLE, value);
  }

  function nearest(element, read) {
    for (var at = element; at; at = at.parentElement) {
      if (namespaceOf(refOf(at)) !== XHTML_NS) continue;
      var value = read(at);
      if (value !== null) return value;
    }
    return null;
  }

  function yesOrNo(attribute, yes, no) {
    return function(element) {
      var value = own(element, attribute);
      return value === '' || value === yes ? true : value === no ? false : null;
    };
  }
  var translates = yesOrNo('translate', 'yes', 'no'), spells = yesOrNo('spellcheck', 'true', 'false');

  function suggests(element) {
    var value = own(element, 'writingsuggestions');
    return value === null ? null : value !== 'false';
  }

  function formOf(element) {
    return FOLLOWS_FORM.indexOf(nameOf(refOf(element))) >= 0 ? element.form : null;
  }

  function capitals(element) {
    var value = own(element, 'autocapitalize');
    if (value) return CAPITALS.hasOwnProperty(value) ? CAPITALS[value] : 'sentences';
    var form = formOf(element);
    return form ? capitals(form) : '';
  }

  function corrects(element) {
    if (isHtml(element, ['input']) && ['url', 'email', 'password'].indexOf(element.type) >= 0) return false;
    var value = own(element, 'autocorrect');
    if (value !== null) return value !== 'off';
    var form = formOf(element);
    return !form || own(form, 'autocorrect') !== 'off';
  }

  function drags(element) {
    var value = oneOf(['true', 'false'], own(element, 'draggable'));
    if (value) return value === 'true';
    return isHtml(element, ['img']) || (isHtml(element, ['a']) && own(element, 'href') !== null);
  }

  define('HTMLElement', {
    get translate() { return nearest(htmlSelf(this), translates) !== false; },
    set translate(value) { kit.setAttribute(this, 'translate', value ? 'yes' : 'no'); },
    get draggable() { return drags(htmlSelf(this)); },
    set draggable(value) { kit.setAttribute(this, 'draggable', String(!!value)); },
    get spellcheck() { return nearest(htmlSelf(this), spells) !== false; },
    set spellcheck(value) { kit.setAttribute(this, 'spellcheck', String(!!value)); },
    get writingSuggestions() { return String(nearest(htmlSelf(this), suggests) !== false); },
    set writingSuggestions(value) { kit.setAttribute(this, 'writingsuggestions', text(value)); },
    get autocapitalize() { return capitals(htmlSelf(this)); },
    set autocapitalize(value) { kit.setAttribute(this, 'autocapitalize', text(value)); },
    get autocorrect() { return corrects(htmlSelf(this)); },
    set autocorrect(value) { kit.setAttribute(this, 'autocorrect', value ? 'on' : 'off'); },
    get contentEditable() { return editing(htmlSelf(this)) || 'inherit'; },
    set contentEditable(value) {
      htmlSelf(this);
      value = lowered(text(value));
      if (value === 'inherit') kit.removeAttribute(refOf(this), 'contenteditable');
      else if (oneOf(EDITABLE, value)) kit.setAttribute(this, 'contenteditable', value);
      else throw new DOMException('This is no way to edit an element', 'SyntaxError');
    },
    get isContentEditable() { return (nearest(htmlSelf(this), editing) || 'false') !== 'false'; },
    get inputMode() { return oneOf(INPUT_MODES, own(htmlSelf(this), 'inputmode')) || ''; },
    set inputMode(value) { kit.setAttribute(this, 'inputmode', text(value)); },
    get enterKeyHint() { return oneOf(ENTER_KEYS, own(htmlSelf(this), 'enterkeyhint')) || ''; },
    set enterKeyHint(value) { kit.setAttribute(this, 'enterkeyhint', text(value)); },
    get accessKeyLabel() { htmlSelf(this); return ''; }
  });
