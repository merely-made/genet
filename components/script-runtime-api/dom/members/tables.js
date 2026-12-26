
  var parts = kit.tableParts;
  var SECTIONS = ['thead', 'tbody', 'tfoot'];

  function partList(which) {
    return once(function(owner) {
      return kit.liveElements(owner, '', function(ref, append) { parts(ref, which, append); });
    });
  }
  function partAt(ref, index) { return wrap(parts(ref, String(index))); }
  function partCount(ref) { return +parts(ref, 'count'); }
  function checkedIndex(index, count) {
    index = index | 0;
    if (index < -1 || index > count) badIndex();
    return index === count ? -1 : index;
  }
  function insertPart(owner, ref, name, index) {
    index = checkedIndex(index, partCount(ref));
    var made = create(owner, name);
    owner.insertBefore(made, index < 0 ? null : partAt(ref, index));
    return made;
  }
  function deletePart(owner, ref, index) {
    var count = partCount(ref);
    index = index | 0;
    if (index < -1 || index >= count) {
      if (index === -1) return;
      badIndex();
    }
    if (count) partAt(ref, index).remove();
  }
  function firstChildNamed(owner, name) {
    for (var at = owner.firstElementChild; at; at = at.nextElementSibling) {
      if (isHtml(at, [name])) return at;
    }
    return null;
  }

  function putHead(table, head) {
    var at = table.firstElementChild;
    while (at && isHtml(at, ['caption', 'colgroup'])) at = at.nextElementSibling;
    table.insertBefore(head, at);
  }
  var places = {
    caption: function(table, caption) { table.insertBefore(caption, table.firstChild); },
    thead: putHead,
    tfoot: function(table, foot) { table.appendChild(foot); }
  };

  function sectionAccessor(name, Class) {
    return {
      get: function() { htmlRef(this, ['table']); return firstChildNamed(this, name); },
      set: function(value) {
        htmlRef(this, ['table']);
        if (value === undefined) value = null;
        if (value !== null && !(value instanceof globalThis[Class])) throw new TypeError('Expected ' + Class);
        if (value !== null && !isHtml(value, [name])) {
          throw new DOMException('The element is not a ' + name, 'HierarchyRequestError');
        }
        var old = firstChildNamed(this, name);
        if (old) old.remove();
        if (value !== null) places[name](this, value);
      },
      configurable: true, enumerable: true
    };
  }
  function createSection(table, name) {
    htmlRef(table, ['table']);
    var section = firstChildNamed(table, name);
    if (!section) places[name](table, section = create(table, name));
    return section;
  }
  function deleteSection(table, name) {
    htmlRef(table, ['table']);
    var section = firstChildNamed(table, name);
    if (section) section.remove();
  }

  var tableRows = partList('all'), tableBodies = partList('tbody'), sectionRows = partList('all'), rowCells = partList('all');
  define('HTMLTableElement', {
    createCaption() { return createSection(this, 'caption'); },
    deleteCaption() { deleteSection(this, 'caption'); },
    createTHead() { return createSection(this, 'thead'); },
    deleteTHead() { deleteSection(this, 'thead'); },
    createTFoot() { return createSection(this, 'tfoot'); },
    deleteTFoot() { deleteSection(this, 'tfoot'); },
    get tBodies() { htmlRef(this, ['table']); return tableBodies(this); },
    createTBody() {
      htmlRef(this, ['table']);
      var body = create(this, 'tbody'), last = null;
      for (var at = this.lastElementChild; at && !last; at = at.previousElementSibling) {
        if (isHtml(at, ['tbody'])) last = at;
      }
      this.insertBefore(body, last ? last.nextSibling : null);
      return body;
    },
    get rows() { htmlRef(this, ['table']); return tableRows(this); },
    insertRow(index = -1) {
      var ref = htmlRef(this, ['table']), count = partCount(ref);
      index = checkedIndex(index, count);
      var row = create(this, 'tr');
      if (count) {
        var beside = partAt(ref, index);
        beside.parentNode.insertBefore(row, index < 0 ? beside.nextSibling : beside);
        return row;
      }
      var bodies = tableBodies(this);
      if (bodies.length) {
        bodies[bodies.length - 1].appendChild(row);
      } else {
        var body = create(this, 'tbody');
        body.appendChild(row);
        this.appendChild(body);
      }
      return row;
    },
    deleteRow(index) {
      need(1, arguments.length, 'deleteRow');
      deletePart(this, htmlRef(this, ['table']), index);
    }
  });
  Object.defineProperties(HTMLTableElement.prototype, {
    caption: sectionAccessor('caption', 'HTMLTableCaptionElement'),
    tHead: sectionAccessor('thead', 'HTMLTableSectionElement'),
    tFoot: sectionAccessor('tfoot', 'HTMLTableSectionElement')
  });

  define('HTMLTableSectionElement', {
    get rows() { htmlRef(this, SECTIONS); return sectionRows(this); },
    insertRow(index = -1) { return insertPart(this, htmlRef(this, SECTIONS), 'tr', index); },
    deleteRow(index) {
      need(1, arguments.length, 'deleteRow');
      deletePart(this, htmlRef(this, SECTIONS), index);
    }
  });

  function placeIn(list, item) {
    for (var i = 0; i < list.length; i++) if (list[i] === item) return i;
    return -1;
  }
  define('HTMLTableRowElement', {
    get rowIndex() {
      htmlRef(this, ['tr']);
      var table = this.parentNode;
      if (isHtml(table, SECTIONS)) table = table.parentNode;
      return isHtml(table, ['table']) ? placeIn(table.rows, this) : -1;
    },
    get sectionRowIndex() {
      htmlRef(this, ['tr']);
      return isHtml(this.parentNode, ['table'].concat(SECTIONS)) ? placeIn(this.parentNode.rows, this) : -1;
    },
    get cells() { htmlRef(this, ['tr']); return rowCells(this); },
    insertCell(index = -1) { return insertPart(this, htmlRef(this, ['tr']), 'td', index); },
    deleteCell(index) {
      need(1, arguments.length, 'deleteCell');
      deletePart(this, htmlRef(this, ['tr']), index);
    }
  });
  define('HTMLTableCellElement', {
    get cellIndex() {
      htmlRef(this, ['td', 'th']);
      return isHtml(this.parentNode, ['tr']) ? placeIn(this.parentNode.cells, this) : -1;
    }
  });
