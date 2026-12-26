var names = new Map();
function name(thing) { return thing === null ? 'null' : names.get(thing) || String(thing); }
var host = document.getElementById('host'), light = document.getElementById('light');
var tree = host.attachShadow({ mode: 'open' });
tree.innerHTML = '<p id="one"></p><p id="two"><slot id="slot"></slot></p>';
var one = tree.getElementById('one'), two = tree.getElementById('two'), slot = tree.getElementById('slot');
var plain = new EventTarget();
var places = { one: one, two: two, slot: slot, tree: tree, light: light, host: host, body: document.body,
  document: document, window: window, plain: plain };
for (var key in places) names.set(places[key], key);
var log = [];
for (var key in places) places[key].addEventListener('heard', function(event) {
  log.push(name(event.currentTarget) + event.eventPhase + ':' + name(event.target) + '/' + name(event.relatedTarget));
});
function send(type, target, related, options) {
  log = [];
  var event = new FocusEvent(type, Object.assign({ bubbles: true, composed: true, relatedTarget: places[related] || null }, options));
  var answer = places[target].dispatchEvent(event);
  return log.concat('ends ' + name(event.target) + '/' + name(event.relatedTarget) + (answer ? '' : ' refused')).join(' ');
}
var cases = [
  ['host', 'one'], ['host', 'tree'], ['host', 'host'], ['one', 'one'], ['one', 'two'], ['one', 'host'], ['one', 'body'],
  ['one', 'light'], ['body', 'one'], ['body', 'body'], ['one', 'one', { composed: false }], ['one', 'body', { composed: false }],
  ['tree', 'host'], ['tree', 'one'], ['one', 'none'], ['one', 'window'], ['one', 'plain'], ['window', 'one'], ['window', 'body'], ['plain', 'one'],
  ['light', 'two'], ['light', 'slot'], ['light', 'two', { bubbles: false }], ['light', 'light'], ['slot', 'light'],
  ['one', 'body', { bubbles: false }], ['one', 'none', { bubbles: false }]
];
var lines = cases.map(function(given) {
  var heard = send('heard', given[0], given[1], given[2]), unheard = send('unheard', given[0], given[1], given[2]);
  if (heard.slice(heard.indexOf('ends')) !== unheard) heard += ' BUT ' + unheard;
  return given[0] + ' ' + given[1] + ' ' + Object.keys(given[2] || {}).join('') + ' > ' + heard;
});
