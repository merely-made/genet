# genet-proxies

Finds the proxy for an address. It gives [`genet-wire`](../genet-wire/README.md) its
`ProxyFinder`, in three forms:

| | Where the proxy comes from |
| --- | --- |
| `FixedProxies` | One proxy for everything, or one each for `http`, `https` and the rest, with exceptions |
| `ScriptProxies` (feature `script`) | A proxy script (PAC file) from a server or a file |
| `SystemProxies` (feature `system`) | What the computer is set to, which may be any of the above |

`read_proxy` reads a proxy as people type it (`proxy.example:3128`, `socks5://proxy.example`),
`read_answer` what a proxy script answers, `Exceptions` a list of hosts that need no proxy.

```rust
Network::shared().choose(NetworkChoice {
    proxies: Some(Arc::new(SystemProxies::new(None))),
    ..NetworkChoice::default()
});
```

This computer's own addresses never reach a finder. `genet-wire` always connects to them
directly.

## Fixed proxies

- Web sockets take the proxy for "the rest" first, then the one for `https`, as RFC 6455 asks.
- Exceptions are host names, with `*` where wanted, addresses, networks (`10.0.0.0/8`) and
  `<local>` for names without a dot. A port or a scheme can be added.
- `Exceptions::read` lets a name cover its subdomains too, as `no_proxy` does.
  `Exceptions::read_exact` doesn't, as in the lists of Windows and macOS.

## Proxy scripts

There is no standard for these scripts. The de facto one is Netscape's, with Microsoft's
additions for IPv6 (`dnsResolveEx`, `isInNetEx` and others), and all of its functions are here.

- The script runs in Boa on a thread of its own. It has no network or file access beyond its own
  functions, 1,000,000 rounds in a loop and 10 seconds for an answer.
- It hears only `https://host/` of a secure address, since the path may hold secrets. Browsers
  do the same.
- It is read directly, never through a proxy: at most a megabyte, within 15 seconds, over at
  most 5 redirects. After an hour it is read again in the background.
- When it can't be read or fails, the finder given as `otherwise` decides. Without one the
  request fails with `WireError::ProxyScript`, so nothing goes out directly by accident. The
  next attempt to read it comes a minute later.

## The computer's settings

They are read again when 5 seconds have passed since the last time, so a change counts without
a restart.

| System | Source |
| --- | --- |
| Windows | The `Internet Settings` in the registry, for the person or, by policy, for the machine |
| macOS | The network settings (`SCDynamicStore`) |
| Linux and others | `http_proxy`, `https_proxy`, `all_proxy` and `no_proxy`. Without them the desktop's portal (`org.freedesktop.portal.ProxyResolver`) is asked for each site |

When the computer names a script that can't be read, its fixed proxies are used, and without
these a direct connection. Finding a script by itself (WPAD) isn't supported: anyone on the
same network could answer.

## Tests

`cargo test -p genet-proxies` opens no connection. One test asks a made-up portal and needs a
message bus of its own:

```sh
dbus-run-session -- cargo test -p genet-proxies -- --ignored
```

## License

MPL-2.0.
