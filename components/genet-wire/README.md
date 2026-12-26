# genet-wire

Protocol-level HTTP/1, HTTP/2, HTTP/3 and raw WebSocket carriage, extracted
from Genet's active Netfetcher implementation with its original source history
retained. This crate is a Genet capability (moved in from Murm's `wire/` workspace on
2026-11-08, mere cycle-breaks D20, with its history; it was `murm-wire`) and is
independent of Murm's radio and native peer stacks.

`WireRequest` contains a URL, `http::Method`, header pairs, an optional buffered
body and, when the caller knows one, the HTTP/3 route a site offered (`h3`).
`Transport::send` performs one hop and
returns raw status, headers and undecoded chunks, or a `WireError` that says why there
is no answer. It does not follow redirects, add cookies, discover
Alt-Svc, apply CORS/CSP, decode content or choose browser credentials.
HTTP framing may add protocol-required framing headers and normalize header
field ordering; repeated values are retained.

`hyper::DefaultTransport` preserves Netfetcher's compatibility process pool.
`hyper::HttpTransport` supplies a separate pool with explicit TLS trust, retry
policy and an optional response-header deadline. HTTP/3 on that pool requires
its own explicit QUIC configuration. The caller limits body reads and selects
the partition lifetime.

`Network` holds what a person chose for all connections: a `ProxyFinder`, a `NameFinder` and
offline mode. `Network::shared()` belongs to the process, and `DefaultTransport` and
`websocket::connect` follow it. `HttpTransport::with_network` gives a transport one of its own.
The computer's own addresses are always reached directly. HTTP, HTTPS, SOCKS 4 and SOCKS 5
proxies are supported, with a login where the kind has one. `PrivateNames` (feature
`private-names`) is a `NameFinder` over DNS over HTTPS. Finding a proxy is the work of
[`genet-proxies`](../genet-proxies/README.md).

HTTP/3 connections are shared by all requests to the same name over the same route.
`H3Links` opens one in the background when the first request with a route arrives.
That request, and any other until the connection is there, takes TCP. A connection that
nobody used for a minute is closed. One that breaks or can't be opened rests for five
minutes, then twice as long after each further failure, up to a day. A request goes over
TCP after HTTP/3 failed only when the server says it didn't process it, or when its
method is safe. Response bodies stream. `Transport::network_changed` forgets all
connections and rests.

`websocket::connect` accepts an assembled handshake and returns the raw
connection and handshake response. `connect_with` accepts a host-selected TLS
configuration. Both take the `Network` to follow. Browser refusals must happen before this call, and cookies returned
by the handshake remain the browser policy owner's responsibility.

The engine has no dependency on Genet or Netfetcher. Netfetcher keeps its crate
name, version, default feature set and public Fetch/WebSocket entry points,
using a small adapter to this engine.
