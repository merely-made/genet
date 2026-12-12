// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

(function() {
  // `globalThis` here is already the browsing context's WindowProxy: the host
  // installs it as the realm's global `this` before this bootstrap runs, so
  // every reference an author can reach - `window`, `self`, `frames`, `parent`,
  // `top`, `contentWindow`, `globalThis` and the global `this` - is that one
  // object, and the identity survives a navigation that replaces the realm. The
  // proxy is transparent while this runs, so what it defines lands on the
  // global object behind it.
  var g = globalThis;
  // HTML's [LegacyUnforgeable] attributes are defined on the *Window*, not
  // through the browsing context's WindowProxy: a non-configurable property
  // defined through a Proxy pins its descriptor on the proxy's target for good,
  // and these have to outlive the navigations that replace the Window. The
  // value they answer with is still the proxy.
  var w = typeof __windowProxyGlobal === 'object' && __windowProxyGlobal
    ? __windowProxyGlobal : g;
  // A writable global binding, including for strict scripts assigning to
  // the unqualified identifier. Worker globals install their own name.
  var windowName = '';
  Object.defineProperty(w, 'name', {
    enumerable: true,
    configurable: true,
    get: function() { return windowName; },
    set: function(value) { windowName = `${value}`; }
  });
  Object.defineProperty(g, 'self', {
    enumerable: true,
    configurable: true,
    get: function() { return g; },
    set: function(v) {
      Object.defineProperty(g, 'self', {
        value: v, writable: true, enumerable: true, configurable: true
      });
    }
  });
  Object.defineProperty(w, 'window', {
    enumerable: true,
    configurable: false,
    get: function() { return g; }
  });
})();
