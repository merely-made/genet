# Network settings: proxies, private name lookup, offline, and why a load failed

**Status (2026-12-24).** Phases 1 to 3 built. Phase 4 is open.

Turnstone's taxonomy row O16 asks for a proxy (none, the system's, a manual one, a proxy script),
DNS over HTTPS and offline mode as settings, applied to netfetcher and every engine, and for the
engines that ignore one to be named
([user agent taxonomy](https://github.com/merely-made/turnstone/blob/main/design_docs/2026-11-02_user_agent_taxonomy_plan.md)).
This plan holds Genet's part. What a person sees and what is stored are Turnstone's.

## Design

**One choice for every connection.** `genet_wire::Network` holds a `NetworkChoice`: who finds the
proxy, who looks up names, and whether to stay offline. `Network::shared()` belongs to the
process, and `DefaultTransport` uses it, so every fetch, page, picture, script and web socket
follows one call of `choose`. A transport with a `Network` of its own is there for whoever must
not follow it, such as the reader of a proxy script. A new choice drops the kept connections, and
offline also ends the answers still arriving.

**Two seams.** `ProxyFinder` names the ways to an address, in order (`Hop::Direct`, or a `Proxy`),
or says why there is none. `NameFinder` gives a host's addresses. `genet-wire` knows no settings
and no scripts. [`genet-proxies`](../components/genet-proxies/README.md) finds proxies;
`genet_wire::PrivateNames` looks names up over HTTPS.

**Rules that hold for every choice:**

- This computer's own addresses (`localhost`, `127.0.0.0/8`, `::1`) are always direct, and
  reachable offline. Link-local addresses are always direct too, as in other browsers.
- Nothing goes out directly unless a finder says so. A proxy that refuses, or a script that can't
  be read, ends in an error that names it.
- When there are several ways, one that stays silent goes to the end of the list for five minutes.
- A proxy looks names up itself. Otherwise the name of each site would still be asked in the clear.
- No HTTP/3 while a proxy is used, since these proxies carry only TCP.
- A proxy's login is never printed, not in `Debug` output either.

**Why a load failed.** `Transport::send` gives a `WireError` where it gave nothing, and
`Response::unreached` hands it on: offline, no address, the name service silent, refused, silent,
the certificate's fault, the proxy's fault, broken off. A page still learns only "network error",
as Fetch wants. The reason is for the person.

**Offline.** The page cache then answers from any kept copy, however old, for ordinary loads, as
RFC 9111 (section 4.2.4) allows for a disconnected cache. Reloads, forms and addresses never
kept fail with "offline mode is on".

**Private name lookup** follows RFC 8484: one `POST` for IPv4 and one for IPv6, padded (RFC 8467),
asking the service not to pass the person's network on (RFC 7871). Answers are kept as long as
they last, between 10 seconds and a day. With `or_system`, the computer's own lookup steps in when
the service is silent. Without it the load fails and names the service.

**Proxy scripts run in Boa,** the engine we already carry, with its own limits on loops and
recursion and none of a page's functions. `script-engine-api` can't limit a running script yet,
so the crate uses Boa directly.

## Phases

### Phase 1: the wire

**Done when:** pages and web sockets go through HTTP, HTTPS, SOCKS 4 and SOCKS 5 proxies, with and
without a login; a silent proxy is passed over; offline holds; a new choice counts at once; each
failure has a reason.

### Phase 2: Fetch

**Done when:** netfetcher hands the reason on, and serves kept answers offline.

### Phase 3: finding the proxy

**Done when:** fixed proxies with exceptions, proxy scripts, and the settings of Windows, macOS
and Linux desktops each give the right way for an address.

### Phase 4: the rest of Genet

**Done when:** WebRTC follows the choice or is refused while a proxy is set, and the web tests
that read network errors pass as before.

## Open

- `genet-rtc` opens its own sockets and looks names up itself, so it follows none of this. With a
  proxy it would show the person's own address.
- Finding a proxy script by itself (WPAD) is left out: anyone on the network could answer.
- `Untrusted` names the certificate's fault. Letting a person go on in spite of it is release
  hardening's work in Turnstone.
- Encrypted Client Hello, so that the name isn't sent in the clear when the connection opens.

## Findings

### 2026-12-24 libraries

- `hyper-util` 0.1.22 has the handshakes for CONNECT, SOCKS 4 and SOCKS 5. Its `Tunnel` takes only
  a plain 200, and its errors say "login wanted" only in their `Debug` text (`dial.rs`, `refusal`).
- `hickory-proto` 0.26 reads and writes DNS messages. The full resolver isn't needed.
- No maintained crate runs proxy scripts without bringing a C library or an engine of its own.
- `windows-registry`, `system-configuration` and `zbus` were already in Turnstone's lock.

### 2026-12-24 how systems say it

- Windows writes `socks=` for SOCKS 4. Its list of exceptions, like that of macOS, doesn't cover
  subdomains; `no_proxy` does.
- On Linux the portal answers for GNOME and KDE alike, scripts included. It returns an error for
  one odd address without being gone, so only a missing service or silence makes the finder rest
  (`desktop.rs`, `is_about_the_address`).

## Progress

- 2026-12-24: Phases 1 to 3
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-24_network_settings_plan_receipts.md)).
