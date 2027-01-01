var logged = ['pointerover', 'pointerdown', 'pointermove', 'pointerup', 'pointercancel', 'pointerout',
  'gotpointercapture', 'lostpointercapture', 'mouseover', 'mousedown', 'mousemove', 'mouseup',
  'mouseout', 'click', 'dblclick', 'auxclick', 'contextmenu', 'focus', 'blur', 'focusin', 'focusout',
  'input', 'change'];
var entering = ['pointerenter', 'pointerleave', 'mouseenter', 'mouseleave'];

function named(node) {
  if (!node) return '-';
  if (node === window) return 'window';
  if (node === document) return 'document';
  return node.id || node.localName;
}
function say(text) { top.console.log((window.frame_name || '') + text); }
function line(event) {
  var parts = [event.type, named(event.target)];
  if ('relatedTarget' in event) parts.push('from ' + named(event.relatedTarget));
  if (event instanceof MouseEvent) {
    parts.push('b' + event.button + '/' + event.buttons, 'd' + event.detail,
      'at ' + event.clientX + ',' + event.clientY);
    ['ctrlKey', 'shiftKey', 'altKey', 'metaKey'].forEach(function(key) {
      if (event[key]) parts.push(key);
    });
  }
  if (event instanceof PointerEvent) {
    parts.push('p' + event.pointerId, event.pointerType, event.isPrimary ? 'primary' : 'other',
      event.width + 'x' + event.height, event.pressure);
  }
  return parts.join(' ');
}
function log(event) { say(line(event)); }
logged.forEach(function(type) { addEventListener(type, log, true); });
entering.forEach(function(type) { document.addEventListener(type, log, true); });
addEventListener('dragstart', function(event) { event.preventDefault(); });
