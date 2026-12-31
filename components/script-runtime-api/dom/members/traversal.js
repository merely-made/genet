
  var walk = globalThis.__walk, traversal = kit.traversal;
  delete globalThis.__walk;
  var ACCEPT = 1, REJECT = 2, SKIP = 3;

  Object.defineProperty(globalThis, 'NodeFilter', {
    value: { NodeFilter() { throw new TypeError('Illegal constructor'); } }.NodeFilter,
    writable: true, configurable: true
  });
  Object.entries({
    FILTER_ACCEPT: ACCEPT, FILTER_REJECT: REJECT, FILTER_SKIP: SKIP,
    SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 0x1, SHOW_ATTRIBUTE: 0x2, SHOW_TEXT: 0x4, SHOW_CDATA_SECTION: 0x8,
    SHOW_ENTITY_REFERENCE: 0x10, SHOW_ENTITY: 0x20, SHOW_PROCESSING_INSTRUCTION: 0x40, SHOW_COMMENT: 0x80,
    SHOW_DOCUMENT: 0x100, SHOW_DOCUMENT_TYPE: 0x200, SHOW_DOCUMENT_FRAGMENT: 0x400, SHOW_NOTATION: 0x800
  }).forEach(function(entry) {
    Object.defineProperty(NodeFilter, entry[0], { value: entry[1], enumerable: true });
  });

  function shows(state, node) { return !!(state.show & (1 << (node.nodeType - 1))); }
  function judge(state, node) {
    if (state.isActive) throw new DOMException('The filter is already running', 'InvalidStateError');
    if (!shows(state, node)) return SKIP;
    var filter = state.filter;
    if (filter === null) return ACCEPT;
    state.isActive = true;
    try {
      if (typeof filter === 'function') return kit.apply(filter, undefined, [node]) & 0xFFFF;
      var accept = filter.acceptNode;
      if (typeof accept !== 'function') throw new TypeError('The filter has no acceptNode function');
      return kit.apply(accept, filter, [node]) & 0xFFFF;
    } finally {
      state.isActive = false;
    }
  }
  function nodeFrom(state, node, how) { return wrap(walk(refOf(node), refOf(state.root), state.show, how)); }

  function newState(name, count, root, show, filter) {
    need(1, count, name);
    nodeRef(root);
    if (filter === undefined) filter = null;
    if (filter !== null && typeof filter !== 'object' && typeof filter !== 'function') {
      throw new TypeError(name + ': the filter is no object');
    }
    return { root: root, show: show === undefined ? -1 : show | 0, filter: filter, node: root, isBefore: true, isActive: false };
  }
  var walkerStates = new WeakMap(), iteratorStates = new WeakMap();
  function stateIn(states, object) {
    var state = get(states, object);
    if (!state) throw new TypeError('Illegal invocation');
    return state;
  }

  defineClass('TreeWalker');
  function walkInto(state, isFirst) {
    var node = isFirst ? state.node.firstChild : state.node.lastChild;
    while (node !== null) {
      var result = judge(state, node);
      if (result === ACCEPT) return state.node = node;
      var next = result === SKIP ? isFirst ? node.firstChild : node.lastChild : null;
      while (next === null) {
        next = isFirst ? node.nextSibling : node.previousSibling;
        if (next !== null) break;
        node = node.parentNode;
        if (node === null || node === state.root || node === state.node) return null;
      }
      node = next;
    }
    return null;
  }
  function walkBeside(state, isNext) {
    var node = state.node;
    if (node === state.root) return null;
    for (;;) {
      var sibling = isNext ? node.nextSibling : node.previousSibling;
      while (sibling !== null) {
        node = sibling;
        var result = judge(state, node);
        if (result === ACCEPT) return state.node = node;
        sibling = isNext ? node.firstChild : node.lastChild;
        if (result === REJECT || sibling === null) sibling = isNext ? node.nextSibling : node.previousSibling;
      }
      node = node.parentNode;
      if (node === null || node === state.root || judge(state, node) === ACCEPT) return null;
    }
  }
  define('TreeWalker', {
    get root() { return stateIn(walkerStates, this).root; },
    get whatToShow() { return stateIn(walkerStates, this).show >>> 0; },
    get filter() { return stateIn(walkerStates, this).filter; },
    get currentNode() { return stateIn(walkerStates, this).node; },
    set currentNode(node) {
      var state = stateIn(walkerStates, this);
      nodeRef(node);
      state.node = node;
    },
    parentNode() {
      var state = stateIn(walkerStates, this), node = state.node;
      while (node !== null && node !== state.root) {
        node = node.parentNode;
        if (node !== null && judge(state, node) === ACCEPT) return state.node = node;
      }
      return null;
    },
    firstChild() { return walkInto(stateIn(walkerStates, this), true); },
    lastChild() { return walkInto(stateIn(walkerStates, this), false); },
    previousSibling() { return walkBeside(stateIn(walkerStates, this), false); },
    nextSibling() { return walkBeside(stateIn(walkerStates, this), true); },
    previousNode() {
      var state = stateIn(walkerStates, this), node = state.node, found;
      if (state.filter === null && !state.isActive) {
        if (node === state.root) return null;
        found = nodeFrom(state, node, 'p');
        if (found) state.node = found;
        return found;
      }
      while (node !== state.root) {
        var sibling = node.previousSibling;
        while (sibling !== null) {
          node = sibling;
          var result = judge(state, node);
          while (result !== REJECT && (found = node.lastChild) !== null) {
            node = found;
            result = judge(state, node);
          }
          if (result === ACCEPT) return state.node = node;
          sibling = node.previousSibling;
        }
        if (node === state.root || node.parentNode === null) return null;
        node = node.parentNode;
        if (judge(state, node) === ACCEPT) return state.node = node;
      }
      return null;
    },
    nextNode() {
      var state = stateIn(walkerStates, this), node = state.node, result = ACCEPT;
      for (;;) {
        node = nodeFrom(state, node, result === REJECT ? 's' : 'n');
        if (node === null) return null;
        result = judge(state, node);
        if (result === ACCEPT) return state.node = node;
      }
    }
  });

  defineClass('NodeIterator');
  function iterate(state, isNext) {
    var node = state.node, isBefore = state.isBefore;
    for (;;) {
      if (isBefore === isNext) {
        isBefore = !isNext;
      } else {
        node = isNext || node !== state.root ? nodeFrom(state, node, isNext ? 'n' : 'p') : null;
        if (node === null) return null;
      }
      if (judge(state, node) !== ACCEPT) continue;
      state.node = node;
      state.isBefore = isBefore;
      return node;
    }
  }
  define('NodeIterator', {
    get root() { return stateIn(iteratorStates, this).root; },
    get referenceNode() { return stateIn(iteratorStates, this).node; },
    get pointerBeforeReferenceNode() { return stateIn(iteratorStates, this).isBefore; },
    get whatToShow() { return stateIn(iteratorStates, this).show >>> 0; },
    get filter() { return stateIn(iteratorStates, this).filter; },
    nextNode() { return iterate(stateIn(iteratorStates, this), true); },
    previousNode() { return iterate(stateIn(iteratorStates, this), false); },
    detach() { stateIn(iteratorStates, this); }
  });

  function eachLeaving(top, leave) {
    var kept = [], isLeaf = !top.hasChildNodes();
    traversal.iterators.forEach(function(entry) {
      var state = entry.deref();
      if (!state) return;
      kept.push(entry);
      if (isLeaf ? state.node === top : top.contains(state.node)) leave(state);
    });
    traversal.iterators = kept;
  }
  function leaveTo(state, next, fallback) {
    if (state.isBefore && next) {
      state.node = next;
      return;
    }
    state.node = fallback();
    state.isBefore = false;
  }
  function anyNodeFrom(state, node, how) { return wrap(walk(refOf(node), refOf(state.root), -1, how)); }
  if (!traversal.leaveNode) {
    traversal.leaveNode = function(node) {
      eachLeaving(node, function(state) {
        if (node.contains(state.root)) return;
        leaveTo(state, anyNodeFrom(state, node, 's'), function() { return anyNodeFrom(state, node, 'p'); });
      });
    };
    traversal.leaveChildren = function(parent) {
      eachLeaving(parent, function(state) {
        if (state.node === parent || state.root !== parent && parent.contains(state.root)) return;
        leaveTo(state, anyNodeFrom(state, parent, 's'), function() { return parent; });
      });
    };
  }

  define('Document', {
    createTreeWalker(root) {
      nodeRef(this);
      var walker = Object.create(TreeWalker.prototype);
      set(walkerStates, walker, newState('createTreeWalker', arguments.length, root, arguments[1], arguments[2]));
      return walker;
    },
    createNodeIterator(root) {
      nodeRef(this);
      var iterator = Object.create(NodeIterator.prototype);
      var state = newState('createNodeIterator', arguments.length, root, arguments[1], arguments[2]);
      set(iteratorStates, iterator, state);
      traversal.iterators.push(new WeakRef(state));
      return iterator;
    }
  });
