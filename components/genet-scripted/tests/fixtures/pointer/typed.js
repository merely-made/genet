['keydown', 'keypress', 'keyup', 'beforeinput', 'compositionstart', 'selectstart'].forEach(function(type) {
  addEventListener(type, function(event) {
    var parts = [event.type, named(event.target)];
    if ('key' in event) parts.push(JSON.stringify(event.key), event.code);
    if ('inputType' in event) parts.push(event.inputType, JSON.stringify(event.data));
    say(parts.join(' '));
  }, true);
});
function state() {
  say('active ' + named(document.activeElement) + ' ' + document.hasFocus());
}
