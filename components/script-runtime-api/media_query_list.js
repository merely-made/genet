(function() {
  var agent = globalThis.__agentTimers, core = globalThis.__eventCore;
  var hasListeners = agent.eventHasListeners, notices = agent.eventListenerNotices, trust = agent.domEventTrust;
  var evaluate = globalThis.__matchMedia, define = Object.defineProperties;
  var descriptors = Object.getOwnPropertyDescriptors, apply = Reflect.apply;
  var records = new WeakMap(), events = new WeakMap(), listening = [];
  var created = 0, reports = 0;

  function internal(map, object) {
    var state = object !== null && typeof object === 'object' ? map.get(object) : undefined;
    if (!state) throw new TypeError('Illegal invocation');
    return state;
  }
  function holds(query) { return String(evaluate(query)).charAt(0) === '1'; }

  function MediaQueryListEvent(type, init) {
    if (!new.target) throw new TypeError('MediaQueryListEvent requires new');
    if (arguments.length < 1) throw new TypeError('MediaQueryListEvent requires 1 argument');
    init = init === undefined || init === null ? {} : init;
    Event.call(this, String(type), init);
    var media = init.media;
    events.set(this, { media: media === undefined ? '' : String(media), matches: !!init.matches });
  }
  MediaQueryListEvent.prototype = Object.create(Event.prototype);
  Object.defineProperty(MediaQueryListEvent.prototype, 'constructor',
    { value: MediaQueryListEvent, configurable: true, writable: true });
  Object.setPrototypeOf(MediaQueryListEvent, Event);
  define(MediaQueryListEvent.prototype, descriptors({
    get media() { return internal(events, this).media; },
    get matches() { return internal(events, this).matches; },
  }));

  function MediaQueryList() { throw new TypeError('Illegal constructor'); }
  MediaQueryList.prototype = Object.create(EventTarget.prototype);
  Object.defineProperty(MediaQueryList.prototype, 'constructor',
    { value: MediaQueryList, configurable: true, writable: true });
  Object.setPrototypeOf(MediaQueryList, EventTarget);
  function handle(event) {
    var handler = records.get(this).onchange;
    if (typeof handler === 'function' && apply(handler, this, [event]) === false) event.preventDefault();
  }
  define(MediaQueryList.prototype, descriptors({
    get media() { return internal(records, this).media; },
    get matches() { return holds(internal(records, this).media); },
    addListener(callback) {
      internal(records, this);
      if (arguments.length < 1) throw new TypeError('addListener requires 1 argument');
      core.add(this, undefined, 'change', callback, false);
    },
    removeListener(callback) {
      internal(records, this);
      if (arguments.length < 1) throw new TypeError('removeListener requires 1 argument');
      core.remove(this, undefined, 'change', callback, false);
    },
    get onchange() { return internal(records, this).onchange; },
    set onchange(value) {
      var record = internal(records, this), before = record.onchange;
      record.onchange = typeof value === 'function' || (value && typeof value === 'object') ? value : null;
      if (before === null && record.onchange !== null) core.add(this, undefined, 'change', handle, false);
      if (before !== null && record.onchange === null) core.remove(this, undefined, 'change', handle, false);
    },
  }));

  [MediaQueryList, MediaQueryListEvent].forEach(function(shape) {
    Object.defineProperty(shape.prototype, Symbol.toStringTag, { value: shape.name, configurable: true });
    Object.defineProperty(globalThis, shape.name, { value: shape, configurable: true, writable: true });
  });

  function listen(list, record) {
    if (record.listening) return;
    record.listening = true;
    if (record.report !== reports) record.matches = holds(record.media);
    var at = listening.length;
    while (at > 0 && listening[at - 1].record.order > record.order) at--;
    listening.splice(at, 0, { list: list, record: record });
  }

  Object.defineProperty(globalThis, 'matchMedia', {
    configurable: true, enumerable: true, writable: true,
    value: function matchMedia(query) {
      if (arguments.length < 1) throw new TypeError('matchMedia requires 1 argument');
      var answer = String(evaluate(String(query))), split = answer.indexOf('\n');
      var list = Object.create(MediaQueryList.prototype);
      var record = {
        media: answer.slice(split + 1), matches: answer.charAt(0) === '1', order: created++,
        report: reports, listening: false, onchange: null,
      };
      records.set(list, record);
      notices.set(list, function() { listen(list, record); });
      return list;
    },
  });

  globalThis.__reevaluateMediaQueries = function() {
    reports++;
    listening = listening.filter(function(entry) {
      entry.record.listening = hasListeners(entry.list);
      return entry.record.listening;
    });
    var changed = listening.filter(function(entry) {
      var matches = holds(entry.record.media), moved = matches !== entry.record.matches;
      entry.record.matches = matches;
      return moved;
    });
    changed.forEach(function(entry) {
      var event = new MediaQueryListEvent('change', { media: entry.record.media, matches: entry.record.matches });
      trust.set(event, true);
      core.dispatch(entry.list, undefined, event, '', false);
    });
  };
})();
