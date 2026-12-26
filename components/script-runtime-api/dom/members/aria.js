
  var ARIA_TEXTS = ('Atomic AutoComplete BrailleLabel BrailleRoleDescription Busy Checked ColCount ColIndex ColIndexText ColSpan ' +
    'Current Description Disabled Expanded HasPopup Hidden Invalid KeyShortcuts Label Level Live Modal MultiLine ' +
    'MultiSelectable Orientation Placeholder PosInSet Pressed ReadOnly Relevant Required RoleDescription RowCount ' +
    'RowIndex RowIndexText RowSpan Selected SetSize Sort ValueMax ValueMin ValueNow ValueText').split(' ');
  var ARIA_LISTS = ['Controls', 'DescribedBy', 'Details', 'ErrorMessage', 'FlowTo', 'LabelledBy', 'Owns'];
  var keptLinks = new WeakMap();

  function elementRef(node) {
    var ref = node !== null && typeof node === 'object' ? refOf(node) : null;
    if (!ref || node.nodeType !== 1) throw new TypeError('Illegal invocation');
    return ref;
  }
  function targetRef(internals) { return refOf(internalsTarget(internals)); }

  function saidBy(attribute) {
    return [{
      get: function() { return attributeOf(elementRef(this), '', attribute); },
      set: function(value) {
        var ref = elementRef(this);
        if (value === null || value === undefined) kit.removeAttribute(ref, attribute);
        else kit.setAttribute(this, attribute, text(value));
      }
    }, {
      get: function() { return internalsOf(targetRef(this), 'defaultOf', attribute); },
      set: function(value) {
        var ref = targetRef(this);
        if (value === null || value === undefined) internalsOf(ref, 'noDefault', attribute);
        else internalsOf(ref, 'default', attribute, text(value));
      }
    }];
  }

  function linked(ref, op, attribute) {
    var found = [];
    return internalsOf(ref, op, attribute, function(node) { found[found.length] = wrap(node); }) === null ? null : found;
  }
  function sameList(owner, attribute, found) {
    if (!found) return null;
    var kept = get(keptLinks, owner);
    if (!kept) set(keptLinks, owner, kept = Object.create(null));
    var before = kept[attribute];
    if (before && before.length === found.length && found.every(function(node, i) { return node === before[i]; })) return before;
    return kept[attribute] = Object.freeze(found);
  }
  function listed(value) {
    if (value === null || value === undefined) return null;
    return idlList(value, function(node) {
      if (!isAnyElement(node)) throw new TypeError('The list holds something that is not an element');
      return refOf(node);
    });
  }
  function single(value) {
    if (value === null || value === undefined) return null;
    if (!isAnyElement(value)) throw new TypeError('The value is not an element');
    return [refOf(value)];
  }
  function linksTo(attribute, read, shown) {
    return [{
      get: function() { return shown(this, attribute, linked(elementRef(this), 'links', attribute)); },
      set: function(value) {
        var ref = elementRef(this), refs = read(value);
        if (!refs) return void kit.removeAttribute(ref, attribute);
        kit.setAttribute(this, attribute, '');
        kit.apply(internalsOf, undefined, [ref, 'link', attribute].concat(refs));
      }
    }, {
      get: function() { return shown(this, attribute, linked(targetRef(this), 'defaultLinks', attribute)); },
      set: function(value) {
        var ref = targetRef(this), refs = read(value);
        if (refs) kit.apply(internalsOf, undefined, [ref, 'defaultLink', attribute].concat(refs));
        else internalsOf(ref, 'noDefaultLink', attribute);
      }
    }];
  }
  function mixIn(member, pair) {
    [Element, ElementInternals].forEach(function(Class, i) {
      Object.defineProperty(Class.prototype, member, {
        get: pair[i].get, set: pair[i].set, configurable: true, enumerable: true
      });
    });
  }

  mixIn('role', saidBy('role'));
  ARIA_TEXTS.forEach(function(name) { mixIn('aria' + name, saidBy('aria-' + name.toLowerCase())); });
  ARIA_LISTS.forEach(function(name) {
    mixIn('aria' + name + 'Elements', linksTo('aria-' + name.toLowerCase(), listed, sameList));
  });
  mixIn('ariaActiveDescendantElement', linksTo('aria-activedescendant', single, function(owner, attribute, found) {
    return found && found[0] || null;
  }));
