
  var renderedText = globalThis.__renderedText;
  delete globalThis.__renderedText;
  var newFragment = Document.prototype.createDocumentFragment, newText = Document.prototype.createTextNode;
  var appendTo = Node.prototype.appendChild, replaceIn = Node.prototype.replaceChild;
  var fillWith = Element.prototype.replaceChildren, removeNode = CharacterData.prototype.remove;
  var addData = CharacterData.prototype.appendData;
  var writtenText = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');

  function htmlSelf(element) {
    kit.elementRef(element);
    return element;
  }

  function shownText(element) {
    var shown = renderedText(refOf(htmlSelf(element)));
    return shown === null ? kit.apply(writtenText.get, element, []) : shown;
  }

  function linesOf(value) {
    var lines = [], start = 0;
    for (var i = 0; i < value.length; i++) {
      var unit = value.charCodeAt(i);
      if (unit !== 10 && unit !== 13) continue;
      lines.push(value.slice(start, i));
      if (unit === 13 && value.charCodeAt(i + 1) === 10) i++;
      start = i + 1;
    }
    lines.push(value.slice(start));
    return lines;
  }

  function fragmentOf(element, lines) {
    var owner = kit.ownerDocument(element), fragment = kit.apply(newFragment, owner, []);
    for (var i = 0; i < lines.length; i++) {
      if (i) kit.apply(appendTo, fragment, [create(element, 'br')]);
      if (lines[i] !== '') kit.apply(appendTo, fragment, [kit.apply(newText, owner, [lines[i]])]);
    }
    return fragment;
  }

  function joinNext(node) {
    var next = node.nextSibling;
    if (!next || next.nodeType !== 3) return;
    kit.apply(addData, node, [next.data]);
    kit.apply(removeNode, next, []);
  }

  define('HTMLElement', {
    get innerText() { return shownText(this); },
    set innerText(value) {
      kit.elementRef(this);
      var lines = linesOf(value === null ? '' : text(value));
      if (lines.length === 1) kit.apply(writtenText.set, this, [lines[0]]);
      else kit.apply(fillWith, this, [fragmentOf(this, lines)]);
    },
    get outerText() { return shownText(this); },
    set outerText(value) {
      kit.elementRef(this);
      var lines = linesOf(value === null ? '' : text(value));
      var parent = this.parentNode, next = this.nextSibling, previous = this.previousSibling;
      if (!parent) throw new DOMException('The element has no parent', 'NoModificationAllowedError');
      var fragment = fragmentOf(this, lines);
      if (!fragment.firstChild) {
        kit.apply(appendTo, fragment, [kit.apply(newText, kit.ownerDocument(this), [''])]);
      }
      kit.apply(replaceIn, parent, [fragment, this]);
      if (next && next.previousSibling && next.previousSibling.nodeType === 3) joinNext(next.previousSibling);
      if (previous && previous.nodeType === 3) joinNext(previous);
    }
  });
