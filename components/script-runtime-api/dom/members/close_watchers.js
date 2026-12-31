
  var layers = kit.layers, cancelTask = globalThis.__cancelTask, queueTask = globalThis.__queueTask;
  var documentRef = document.__ref, askLayers = kit.askLayers, now = Date.now;
  var watcherGroups = [], groupsAllowed = 1, nextAllowsGroup = true;
  var LASTING = 5000, activation = { last: -Infinity, spent: -Infinity, consumed: false };

  function asks(node, op, given) { return askLayers(refOf(node), op, given) === '1'; }
  function isActive() { return askLayers(documentRef, 'active') === '1'; }
  function isConnected(node) { return asks(node, 'connected'); }
  function isInside(node, holder) { return asks(node, 'inside', refOf(holder)); }

  layers.activated = function() {
    var time = now(), frame = kit.embeddingFrame();
    activation.last = time;
    activation.consumed = false;
    if (nextAllowsGroup) groupsAllowed++;
    nextAllowsGroup = false;
    var above = frame && kit.platform(kit.ownerDocument(frame));
    if (above && above.layers !== layers) above.layers.activated();
  };
  function hasHistoryActivation() { return activation.last !== activation.spent; }
  function isTransientlyActive() {
    var time = now();
    return !activation.consumed && time >= activation.last && time < activation.last + LASTING;
  }

  Object.defineProperty(globalThis, '__windowActivation', { configurable: true, value: function(action) {
    var active = isTransientlyActive();
    if (action === 'consume') activation.consumed = true;
    return active ? '1' : '0';
  } });

  function establishWatcher(cancel, close, isEnabled) {
    var watcher = { cancel: cancel, close: close, isEnabled: isEnabled, isCanceling: false };
    if (watcherGroups.length < groupsAllowed) watcherGroups.push([watcher]);
    else watcherGroups[watcherGroups.length - 1].push(watcher);
    nextAllowsGroup = true;
    return watcher;
  }
  function isWatching(watcher) {
    return watcherGroups.some(function(group) { return group.indexOf(watcher) >= 0; });
  }
  function destroyWatcher(watcher) {
    watcherGroups = watcherGroups.map(function(group) {
      return group.filter(function(one) { return one !== watcher; });
    }).filter(function(group) { return group.length > 0; });
  }
  function closeWatcher(watcher) {
    if (!isWatching(watcher) || !watcher.isEnabled() || !isActive()) return;
    destroyWatcher(watcher);
    watcher.close();
  }
  function requestClose(watcher, needsActivation) {
    if (!isWatching(watcher) || !watcher.isEnabled() || watcher.isCanceling || !isActive()) return true;
    var canPrevent = !needsActivation || watcherGroups.length < groupsAllowed && hasHistoryActivation();
    watcher.isCanceling = true;
    var goesOn = true;
    try { goesOn = watcher.cancel(canPrevent); } finally { watcher.isCanceling = false; }
    if (!goesOn) {
      activation.spent = activation.last;
      return false;
    }
    closeWatcher(watcher);
    return true;
  }
  layers.closeRequested = function() {
    if (!isActive()) return false;
    layers.findDialogs();
    var group = watcherGroups[watcherGroups.length - 1], didClose = false;
    if (group) {
      for (var i = group.length - 1; i >= 0; i--) {
        if (group[i].isEnabled()) didClose = true;
        if (!requestClose(group[i], true)) break;
      }
    }
    if (groupsAllowed > 1) groupsAllowed--;
    return didClose;
  };
  Object.defineProperty(globalThis, '__closeWatchers', { configurable: true, value: {
    __proto__: null, establish: establishWatcher, request: requestClose, close: closeWatcher,
    destroy: destroyWatcher, isActive: isActive, isTransientlyActive: isTransientlyActive,
    wasActivated: function() { return activation.last !== -Infinity; }
  } });

  var layerStates = kit.layerStates;
  function layerState(node) {
    var state = get(layerStates, node);
    if (state === undefined) {
      set(layerStates, node, state = {
        previous: null, dialogTask: null, popoverTask: null, detailsTask: null, mode: null, trigger: null,
        isShowing: false, isHiding: false, isModal: false, isForced: false,
        dialogWatcher: null, popoverWatcher: null, result: '', wanted: null, wantedBy: null
      });
    }
    return state;
  }
  function attributeText(node, name) { return attributeOf(refOf(node), '', name); }
  function attributeWord(node, name) {
    var value = attributeText(node, name);
    return value === null || value === undefined ? null : value.toLowerCase();
  }

  function toggles(node, type, from, to, source, cancelable) {
    return kit.fire(node, 'ToggleEvent', type, { __proto__: null,
      cancelable: !!cancelable, oldState: from, newState: to, source: source });
  }
  function toggleLater(node, slot, from, to, source) {
    var state = layerState(node), entry = state[slot];
    if (entry) {
      from = entry.from;
      cancelTask(entry.task);
    }
    entry = state[slot] = { from: from, task: null };
    entry.task = queueTask(function() {
      state[slot] = null;
      kit.eventTask(function() { toggles(node, 'toggle', from, to, source); });
    });
  }

  function giveBackFocus(node, state, holds) {
    var previous = state.previous;
    state.previous = null;
    if (previous && holds) kit.focus(refOf(previous), false);
    layers.keepsFocus = false;
    kit.focused();
  }
  function holdsFocus(node) {
    var focused = wrap(kit.focused());
    if (!focused || isInside(focused, node)) return !!focused;
    while (focused && focused !== node) focused = flatParent(focused);
    return !!focused;
  }
  function focusOpened(node, isDialog) {
    var target = askLayers(refOf(node), 'toFocus', isDialog ? '' : 'asked') || (isDialog ? refOf(node) : null);
    if (!target) return;
    if (askLayers(target, 'usable') === '1') kit.focus(target, false);
    askLayers(documentRef, 'focused');
  }
  function layersHere(node) {
    var owner = kit.ownerDocument(node);
    if (owner === document) return layers;
    var platform = kit.platform(owner);
    return platform ? platform.layers : null;
  }
  function gone() { return new DOMException('The document of this element is not shown', 'InvalidStateError'); }
