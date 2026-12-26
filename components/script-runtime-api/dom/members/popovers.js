
  var shownPopovers = [], showingNow = null, hidingCount = 0, hintParent = null, pressedPopover = null;

  function popoverKind(value) {
    if (value === null || value === undefined) return null;
    value = value.toLowerCase();
    return value === '' ? 'auto' : value === 'auto' || value === 'hint' ? value : 'manual';
  }
  function kindOf(node) { return popoverKind(attributeText(node, 'popover')); }
  function inMode(mode) {
    return shownPopovers.filter(function(node) { return layerState(node).mode === mode; });
  }
  function stackedPopovers() { return inMode('auto').concat(inMode('hint')); }
  function countLayers() { layers.isLive = shownPopovers.length > 0 || openDialogs.length > 0 || modalCount > 0; }

  function popoverFault(node, isShown, isStrict) {
    var state = layerState(node);
    if (kindOf(node) === null && (isStrict || !state.isShowing)) {
      return new DOMException('The element has no popover attribute', 'NotSupportedError');
    }
    if (state.isShowing !== isShown) return false;
    if (kit.ownerDocument(node) !== document || !isShown && (!isConnected(node) || !isActive())) return gone();
    if (state.isModal) return new DOMException('The element is open as a dialog', 'InvalidStateError');
    return true;
  }

  function flatParent(node) { return wrap(askLayers(refOf(node), 'flatParent', '')); }
  function lastHolding(list, node) {
    var last = -1;
    for (var at = node; at; at = flatParent(at)) last = Math.max(last, list.indexOf(at));
    return last;
  }
  function popoverAbove(node, source) {
    var list = stackedPopovers(), parent = flatParent(node);
    var at = parent ? lastHolding(list, parent) : -1;
    if (source) at = Math.max(at, lastHolding(list, source));
    return at < 0 ? null : list[at];
  }

  function hideStack(endpoint, mode, givesFocus, fires) {
    var list = inMode(mode), from = list.indexOf(endpoint) + 1, stays = list.slice(0, from);
    list.slice(from).reverse().forEach(function(node) { hidePopover(node, givesFocus, fires, false, null); });
    inMode(mode).reverse().forEach(function(node) {
      if (stays.indexOf(node) < 0) hidePopover(node, givesFocus, false, false, null);
    });
  }
  function hideUntil(endpoint, givesFocus, fires) {
    var isHint = inMode('hint').indexOf(endpoint) >= 0;
    hideStack(endpoint, 'hint', givesFocus, fires);
    hideStack(isHint ? hintParent : endpoint, 'auto', givesFocus, fires);
  }

  function showPopover(node, isStrict, source) {
    function refuse(fault) {
      if (isStrict && fault !== false) throw fault;
    }
    if (showingNow || hidingCount) {
      return refuse(new DOMException('Another popover is being shown or hidden', 'InvalidStateError'));
    }
    var fault = popoverFault(node, false, true);
    if (fault !== true) return refuse(fault);
    showingNow = node;
    try {
      if (!toggles(node, 'beforetoggle', 'closed', 'open', source, true)) return;
      if ((fault = popoverFault(node, false, true)) !== true) return refuse(fault);
      var kind = kindOf(node), mode = kind === 'manual' ? null : kind, above = null, givesBack = false;
      var state = layerState(node), before = wrap(kit.focused());
      if (mode) {
        above = popoverAbove(node, source);
        if (above && layerState(above).mode === 'hint') mode = 'hint';
        hideStack(above, 'hint', false, true);
        if (mode === 'auto') hideStack(above, 'auto', false, true);
        if (kindOf(node) !== kind) {
          return refuse(new DOMException('The popover attribute changed', 'InvalidStateError'));
        }
        if ((fault = popoverFault(node, false, true)) !== true) return refuse(fault);
        givesBack = stackedPopovers().length === 0;
        state.popoverWatcher = establishWatcher(function() { return true; },
          function() { hidePopover(node, true, true, false, null); }, function() { return true; });
      }
      state.mode = mode;
      state.previous = null;
      state.isShowing = true;
      state.trigger = source;
      shownPopovers.push(node);
      countLayers();
      askLayers(refOf(node), 'enter', 'popover');
      if (source) askLayers(refOf(node), 'trigger', refOf(source));
      if (mode === 'hint' && above && layerState(above).mode === 'auto') hintParent = above;
      focusOpened(node, isHtml(node, ['dialog']));
      if (givesBack && kindOf(node) !== null) state.previous = before;
    } finally {
      showingNow = null;
    }
    toggleLater(node, 'popoverTask', 'closed', 'open', source);
  }

  function hidePopover(node, givesFocus, fires, isStrict, source) {
    var fault = popoverFault(node, true, isStrict), state = layerState(node);
    function check() {
      if (fault === true) return true;
      if (isStrict && fault !== false) throw fault;
      return false;
    }
    if (!check()) return;
    var isNested = state.isHiding || showingNow === node;
    var wasHiding = state.isHiding;
    state.isHiding = true;
    if (isNested) fires = false;
    hidingCount++;
    try {
      if (state.mode) {
        if (state.mode === 'hint') hideStack(node, 'hint', givesFocus, fires);
        if (node === hintParent) hideStack(null, 'hint', givesFocus, fires);
        if (state.mode === 'auto') hideStack(node, 'auto', givesFocus, fires);
        fault = popoverFault(node, true, isStrict);
        if (!check()) return;
      }
      if (fires) {
        toggles(node, 'beforetoggle', 'open', 'closed', source, false);
        fault = popoverFault(node, true, isStrict);
        if (!check()) return;
      }
      var holds = givesFocus && holdsFocus(node);
      layers.keepsFocus = holds;
      state.trigger = state.mode = null;
      state.isShowing = false;
      shownPopovers.splice(shownPopovers.indexOf(node), 1);
      countLayers();
      askLayers(refOf(node), 'leave');
      if (node === hintParent || !inMode('hint').length) hintParent = null;
      if (fires) toggleLater(node, 'popoverTask', 'open', 'closed', source);
      giveBackFocus(node, state, holds);
      if (state.popoverWatcher) destroyWatcher(state.popoverWatcher);
      state.popoverWatcher = null;
    } finally {
      state.isHiding = wasHiding;
      hidingCount--;
    }
  }

  function pressPopovers(isDown, target) {
    if (!stackedPopovers().length) return;
    var clicked = clickedPopover(target);
    if (isDown) { pressedPopover = clicked; return; }
    var isSame = clicked === pressedPopover;
    pressedPopover = null;
    if (isSame) hideUntil(clicked, false, true);
  }
  function clickedPopover(target) {
    var list = stackedPopovers(), at = -1;
    for (var node = target; node && at < 0; node = flatParent(node)) at = list.indexOf(node);
    for (node = target; node; node = flatParent(node)) {
      var aimed = aimedPopover(node);
      if (aimed && list.indexOf(aimed) >= 0) {
        at = Math.max(at, list.indexOf(aimed));
        break;
      }
    }
    return at < 0 ? null : list[at];
  }

  function isAnyElement(value) { return value !== null && typeof value === 'object' && value.nodeType === 1 && !!refOf(value); }
  function sourceIn(options, name) {
    if (options === undefined || options === null) return null;
    if (typeof options !== 'object' && typeof options !== 'function') {
      throw new TypeError(name + ' needs a dictionary');
    }
    var source = options.source;
    if (source === undefined) return null;
    if (!isAnyElement(source) || namespaceOf(refOf(source)) !== XHTML_NS) {
      throw new TypeError('The source is not an HTML element');
    }
    return source;
  }
  function onItsPage(node, name, given) {
    var found = layersHere(node);
    if (found) return found[name].apply(undefined, given);
    if (kindOf(node) === null) throw new DOMException('The element has no popover attribute', 'NotSupportedError');
    if (name !== 'hidePopover') throw gone();
  }
  layers.showPopover = showPopover;
  layers.hidePopover = hidePopover;
  function isPopoverShown(node) {
    var state = get(layerStates, node);
    return !!state && state.isShowing;
  }
  define('HTMLElement', {
    get popover() { return popoverKind(attributeOf(htmlRef(this), '', 'popover')); },
    set popover(value) {
      var ref = htmlRef(this);
      if (value === null || value === undefined) kit.removeAttribute(ref, 'popover');
      else kit.setAttribute(this, 'popover', text(value));
    },
    showPopover(options = undefined) {
      htmlRef(this);
      onItsPage(this, 'showPopover', [this, true, sourceIn(options, 'showPopover')]);
    },
    hidePopover() {
      htmlRef(this);
      onItsPage(this, 'hidePopover', [this, true, true, true, null]);
    },
    togglePopover(options = undefined) {
      htmlRef(this);
      var force, source = null;
      if (options !== undefined && options !== null && typeof options !== 'object' && typeof options !== 'function') {
        force = !!options;
      } else if (options) {
        force = options.force;
        if (force !== undefined) force = !!force;
        source = sourceIn(options, 'togglePopover');
      }
      var isShown = isPopoverShown(this);
      if (isShown && !force) onItsPage(this, 'hidePopover', [this, true, true, true, null]);
      else if (!isShown && force !== false) onItsPage(this, 'showPopover', [this, true, source]);
      else {
        var fault = popoverFault(this, isShown, true);
        if (fault !== true && fault !== false) throw fault;
      }
      return isPopoverShown(this);
    }
  });
