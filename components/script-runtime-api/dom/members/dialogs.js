
  var openDialogs = [], modalCount = 0, pressedDialog = null;

  function isOpen(node) { return attributeText(node, 'open') !== null; }
  function closedBy(dialog) {
    var word = attributeWord(dialog, 'closedby');
    if (word === 'any' || word === 'closerequest' || word === 'none') return word;
    return layerState(dialog).isModal ? 'closerequest' : 'none';
  }
  function setUpDialog(dialog) {
    var state = layerState(dialog);
    openDialogs.push(dialog);
    countLayers();
    state.dialogWatcher = establishWatcher(function(canPrevent) {
      return kit.fire(dialog, 'Event', 'cancel', { __proto__: null, cancelable: canPrevent });
    }, function() {
      closeDialog(dialog, state.wanted, state.wantedBy);
    }, function() {
      return state.isForced || closedBy(dialog) !== 'none';
    });
  }
  function cleanUpDialog(dialog) {
    var at = openDialogs.indexOf(dialog), state = layerState(dialog);
    if (at >= 0) openDialogs.splice(at, 1);
    countLayers();
    if (state.dialogWatcher) destroyWatcher(state.dialogWatcher);
    state.dialogWatcher = null;
  }
  function forgetDialogs() {
    openDialogs.slice().forEach(function(dialog) {
      if (!isOpen(dialog) || kit.ownerDocument(dialog) !== document || !isConnected(dialog)) cleanUpDialog(dialog);
    });
  }
  layers.findDialogs = function() {
    if (!isActive()) return;
    forgetDialogs();
    askLayers(documentRef, 'dialogs', function(ref) {
      var dialog = wrap(ref);
      if (openDialogs.indexOf(dialog) < 0) setUpDialog(dialog);
    });
  };
  layers.departed = function() {
    if (openDialogs.length) forgetDialogs();
    var left = [];
    askLayers(documentRef, 'departed', function(ref) { left.push(wrap(ref)); });
    left.forEach(function(node) {
      var state = layerState(node);
      if (state.isModal) {
        state.isModal = false;
        modalCount--;
      }
      if (state.isShowing) hidePopover(node, false, false, false, null);
    });
    if (left.length) countLayers();
  };

  function openDialog(dialog, isModal, source) {
    var state = layerState(dialog);
    if (isOpen(dialog)) {
      if (state.isModal === isModal) return;
      badState('The dialog is open already');
    }
    if (isModal) {
      if (!isActive() || !isConnected(dialog)) throw gone();
      if (state.isShowing) badState('The dialog is shown as a popover');
    }
    if (!toggles(dialog, 'beforetoggle', 'closed', 'open', source, true) || isOpen(dialog)) return;
    if (isModal && (!isConnected(dialog) || state.isShowing)) return;
    toggleLater(dialog, 'dialogTask', 'closed', 'open', source);
    layers.keepsFocus = true;
    try {
      kit.setAttribute(dialog, 'open', '');
      state.previous = wrap(kit.focused());
      if (isModal) {
        if (!state.isModal) modalCount++;
        state.isModal = true;
        countLayers();
        askLayers(refOf(dialog), 'enter', 'modal');
      }
      hideUntil(popoverAbove(dialog, null), false, true);
      if (isActive() && isConnected(dialog)) focusOpened(dialog, true);
    } finally {
      layers.keepsFocus = false;
      kit.focused();
    }
  }
  function closeDialog(dialog, result, source) {
    var state = layerState(dialog);
    if (!isOpen(dialog)) return;
    toggles(dialog, 'beforetoggle', 'open', 'closed', source, false);
    if (!isOpen(dialog)) return;
    toggleLater(dialog, 'dialogTask', 'open', 'closed', source);
    var wasModal = state.isModal, holds = wasModal || holdsFocus(dialog);
    layers.keepsFocus = holds;
    kit.removeAttribute(refOf(dialog), 'open');
    if (wasModal) {
      askLayers(refOf(dialog), 'leave');
      modalCount--;
      countLayers();
    }
    state.isModal = false;
    if (result !== null) state.result = result;
    state.wanted = state.wantedBy = null;
    giveBackFocus(dialog, state, holds);
    queueTask(function() { kit.eventTask(function() { kit.fire(dialog, 'Event', 'close'); }); });
  }
  function requestDialogClose(dialog, result, source) {
    if (!isOpen(dialog) || !isConnected(dialog) || !isActive()) return;
    layers.findDialogs();
    var state = layerState(dialog);
    state.isForced = true;
    state.wanted = result;
    state.wantedBy = source;
    try { requestClose(state.dialogWatcher, false); } finally { state.isForced = false; }
  }
  layers.openDialog = openDialog;
  layers.closeDialog = closeDialog;
  layers.requestDialogClose = requestDialogClose;

  function clickedDialog(target) {
    if (target && isHtml(target, ['dialog']) && isOpen(target) && layerState(target).isModal &&
        asks(target, 'outside')) return null;
    for (var node = target; node; node = flatParent(node)) {
      if (isHtml(node, ['dialog']) && isOpen(node)) return node;
    }
    return null;
  }
  layers.pressed = function(isDown, target) {
    var node = target && typeof target === 'object' && refOf(target) ? target : null;
    if (isDown) layers.activated();
    pressPopovers(isDown, node);
    layers.findDialogs();
    if (!openDialogs.length) return;
    var clicked = clickedDialog(node);
    if (isDown) { pressedDialog = clicked; return; }
    var isSame = clicked === pressedDialog, top = openDialogs[openDialogs.length - 1];
    pressedDialog = null;
    if (isSame && clicked !== top && closedBy(top) === 'any') requestClose(layerState(top).dialogWatcher, false);
  };
  layers.press = function(isDown, target) {
    var here = target && typeof target === 'object' && refOf(target) ? layersHere(target) : layers;
    if (here) here.pressed(isDown, target);
  };
  layers.submitted = function(form, submitter, point) {
    for (var node = form.parentElement; node && !isHtml(node, ['dialog']); node = node.parentElement);
    if (!node) return;
    var result = null;
    if (submitter) {
      result = isHtml(submitter, ['input']) && attributeWord(submitter, 'type') === 'image'
        ? point : optionalValue(submitter);
    }
    onItsPage(node, 'closeDialog', [node, result, null]);
  };

  function dialogRef(dialog) { return htmlRef(dialog, ['dialog']); }
  function onItsDialogs(dialog, name, given) {
    var found = layersHere(dialog);
    if (found) return found[name].apply(undefined, given);
    if (name === 'openDialog' && given[1]) throw gone();
    if (name === 'openDialog') openDialog.apply(undefined, given);
    if (name === 'closeDialog') closeDialog.apply(undefined, given);
  }
  define('HTMLDialogElement', {
    get returnValue() { dialogRef(this); return layerState(this).result; },
    set returnValue(value) { dialogRef(this); layerState(this).result = text(value); },
    get closedBy() { dialogRef(this); return closedBy(this); },
    set closedBy(value) { dialogRef(this); kit.setAttribute(this, 'closedby', text(value)); },
    show() { dialogRef(this); onItsDialogs(this, 'openDialog', [this, false, null]); },
    showModal() { dialogRef(this); onItsDialogs(this, 'openDialog', [this, true, null]); },
    close(returnValue = undefined) {
      dialogRef(this);
      onItsDialogs(this, 'closeDialog', [this, returnValue === undefined ? null : text(returnValue), null]);
    },
    requestClose(returnValue = undefined) {
      dialogRef(this);
      onItsDialogs(this, 'requestDialogClose', [this, returnValue === undefined ? null : text(returnValue), null]);
    }
  });
