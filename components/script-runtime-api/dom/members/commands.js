
  var COMMANDS = ['toggle-popover', 'show-popover', 'hide-popover', 'close', 'request-close', 'show-modal'];
  var BUTTON_INPUTS = ['button', 'submit', 'image', 'reset'];
  var aimedElements = { popovertarget: new WeakMap(), commandfor: new WeakMap() };

  function optionalValue(button) { return attributeText(button, 'value'); }
  function commandOf(button) {
    var value = attributeText(button, 'command');
    if (value === null) return '';
    if (value.slice(0, 2) === '--') return value;
    value = value.toLowerCase();
    return COMMANDS.indexOf(value) >= 0 ? value : '';
  }
  function aimedElement(button, attribute) {
    var kept = get(aimedElements[attribute], button);
    if (kept) {
      for (var root = button.getRootNode(); root; root = root.host ? root.host.getRootNode() : null) {
        if (root === kept.getRootNode()) return kept;
      }
      return null;
    }
    var id = attributeText(button, attribute);
    return id === null || id === '' ? null : wrap(askLayers(refOf(button), 'byId', id));
  }
  function aims(attribute, names) {
    return {
      get: function() { htmlRef(this, names); return aimedElement(this, attribute); },
      set: function(value) {
        var ref = htmlRef(this, names);
        if (value === null || value === undefined) {
          kit.removeAttribute(ref, attribute);
          return;
        }
        if (!isAnyElement(value)) throw new TypeError('The value is not an element');
        kit.setAttribute(this, attribute, '');
        set(aimedElements[attribute], this, value);
      },
      configurable: true, enumerable: true
    };
  }

  function isButton(node) {
    return isHtml(node, ['button']) ||
      isHtml(node, ['input']) && BUTTON_INPUTS.indexOf(attributeWord(node, 'type')) >= 0;
  }
  function isDisabled(button) { return kit.matches(button, ':disabled'); }
  function submits(button) {
    var word = attributeWord(button, 'type');
    if (isHtml(button, ['input'])) return word === 'submit' || word === 'image';
    return word === 'submit' || word !== 'button' && word !== 'reset' &&
      attributeText(button, 'command') === null && attributeText(button, 'commandfor') === null;
  }
  function popoverTarget(button) {
    if (!isButton(button) || isDisabled(button) || button.form && submits(button)) return null;
    var target = aimedElement(button, 'popovertarget');
    return target && isPopoverElement(target) ? target : null;
  }
  function isPopoverElement(node) { return namespaceOf(refOf(node)) === XHTML_NS && kindOf(node) !== null; }
  function aimedPopover(node) {
    if (!isHtml(node, ['button'])) return popoverTarget(node);
    if (isDisabled(node)) return null;
    var target = aimedElement(node, 'commandfor'), word = attributeWord(node, 'type');
    if (!target) return popoverTarget(node);
    if (node.form && word !== 'button') return null;
    return commandOf(node).slice(-8) === '-popover' && isPopoverElement(target) ? target : null;
  }

  function changePopover(node, shows, source) {
    if (popoverFault(node, !shows, true) !== true) return false;
    if (shows) showPopover(node, false, source);
    else hidePopover(node, true, true, false, source);
    return true;
  }
  layers.used = function(button, origin) {
    if (!isButton(button) || !isActive()) return;
    if (isHtml(button, ['button']) && button.form && attributeWord(button, 'type') !== 'button') return;
    var target = isHtml(button, ['button']) ? aimedElement(button, 'commandfor') : null;
    if (!target) {
      var popover = popoverTarget(button);
      if (!popover) return;
      if (origin && isAnyElement(origin) && isInside(origin, popover) && popover !== button &&
          isInside(popover, button)) return;
      var action = attributeWord(button, 'popovertargetaction'), isShown = isPopoverShown(popover);
      if (action === 'show' && isShown || action === 'hide' && !isShown) return;
      changePopover(popover, !isShown, button);
      return;
    }
    var command = commandOf(button), isCustom = command.slice(0, 2) === '--';
    var isDialog = isHtml(target, ['dialog']), isForPopovers = command.slice(-8) === '-popover';
    if (!command || !isCustom && (namespaceOf(refOf(target)) !== XHTML_NS || !isForPopovers && !isDialog)) return;
    if (!kit.fire(target, 'CommandEvent', 'command',
      { __proto__: null, cancelable: true, command: command, source: button })) return;
    if (!isConnected(target) || isCustom) return;
    if (command === 'hide-popover') changePopover(target, false, button);
    else if (command === 'show-popover') changePopover(target, true, button);
    else if (command === 'toggle-popover') changePopover(target, true, button) || changePopover(target, false, button);
    else if (isPopoverShown(target)) return;
    else if (command === 'show-modal') {
      if (!isOpen(target)) openDialog(target, true, button);
    } else if (isOpen(target)) {
      (command === 'close' ? closeDialog : requestDialogClose)(target, optionalValue(button), button);
    }
  };

  function groupOf(details) {
    var name = attributeText(details, 'name');
    if (!name) return [];
    return kit.items(kit.liveByTagName(details.getRootNode(), 'details')).filter(function(other) {
      return other !== details && isOpen(other) && attributeText(other, 'name') === name;
    });
  }
  layers.detailsOpened = function(details) {
    groupOf(details).forEach(function(other) { kit.removeAttribute(refOf(other), 'open'); });
  };
  layers.watched = { __proto__: null, open: true, popover: true, popovertarget: true, commandfor: true, name: true };
  layers.changed = function(ref, name, old) {
    var node = wrap(ref);
    if (name === 'popovertarget' || name === 'commandfor') {
      kit.forget(aimedElements[name], node);
      return;
    }
    if (namespaceOf(ref) !== XHTML_NS) return;
    if (name === 'name') {
      if (isHtml(node, ['details']) && isOpen(node) && groupOf(node).length) kit.removeAttribute(ref, 'open');
      return;
    }
    var value = attributeText(node, name), here = layersHere(node);
    if (name === 'popover') {
      if (isPopoverShown(node) && popoverKind(old) !== popoverKind(value) && here) {
        here.hidePopover(node, true, true, false, null);
      }
      return;
    }
    if ((old === null) === (value === null)) return;
    if (isHtml(node, ['details'])) kit.detailsToggled(node, value !== null);
    else if (here && isHtml(node, ['dialog'])) here.dialogChanged(node, value !== null);
  };
  layers.dialogChanged = function(dialog, opens) {
    if (!opens) cleanUpDialog(dialog);
    else if (isActive() && isConnected(dialog) && openDialogs.indexOf(dialog) < 0) setUpDialog(dialog);
  };

  var actions = {
    get popoverTargetAction() {
      var value = attributeOf(htmlRef(this, ['button', 'input']), '', 'popovertargetaction');
      value = value === null || value === undefined ? '' : value.toLowerCase();
      return value === 'show' || value === 'hide' ? value : 'toggle';
    },
    set popoverTargetAction(value) {
      htmlRef(this, ['button', 'input']);
      kit.setAttribute(this, 'popovertargetaction', text(value));
    }
  };
  ['HTMLButtonElement', 'HTMLInputElement'].forEach(function(name) {
    define(name, actions);
    Object.defineProperty(globalThis[name].prototype, 'popoverTargetElement',
      aims('popovertarget', ['button', 'input']));
  });
  define('HTMLButtonElement', {
    get type() {
      htmlRef(this, ['button']);
      return submits(this) ? 'submit' : attributeWord(this, 'type') === 'reset' ? 'reset' : 'button';
    },
    set type(value) { htmlRef(this, ['button']); kit.setAttribute(this, 'type', text(value)); },
    get command() { htmlRef(this, ['button']); return commandOf(this); },
    set command(value) { htmlRef(this, ['button']); kit.setAttribute(this, 'command', text(value)); }
  });
  Object.defineProperty(HTMLButtonElement.prototype, 'commandForElement', aims('commandfor', ['button']));
