use std::fmt;
use std::future::{Future, Ready, ready};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine;
use http::{HeaderValue, Uri};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder, MaybeHttpsStream};
use hyper_util::client::legacy::connect::dns::Name;
use hyper_util::client::legacy::connect::proxy::{SocksV4, SocksV5, Tunnel};
use hyper_util::client::legacy::connect::{Connected, Connection, HttpConnector};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tower_service::Service;

use crate::network::{Hop, Login, NameFinder, Proxy, ProxyKind, is_local_name};
use crate::{ProxyFault, WireError};

const PROXY_LIMIT: Duration = Duration::from_secs(20);

type Tcp = HttpConnector<Names>;
type Reached = MaybeHttpsStream<TokioIo<TcpStream>>;
type Opening = Pin<Box<dyn Future<Output = Result<Wire, WireError>> + Send>>;

#[derive(Clone)]
pub(crate) struct Dial {
    hop: Hop,
    direct: Tcp,
    proxy: HttpsConnector<Tcp>,
}

impl Dial {
    pub(crate) fn new(
        hop: Hop,
        names: Option<Arc<dyn NameFinder>>,
        tls: rustls::ClientConfig,
    ) -> Self {
        let tcp = |limit| {
            let mut tcp = HttpConnector::new_with_resolver(Names(names.clone()));
            tcp.enforce_http(false);
            tcp.set_connect_timeout(limit);
            tcp
        };
        Self {
            hop,
            direct: tcp(None),
            proxy: HttpsConnectorBuilder::new()
                .with_tls_config(tls)
                .https_or_http()
                .enable_http1()
                .wrap_connector(tcp(Some(PROXY_LIMIT))),
        }
    }

    pub(crate) async fn open(self, target: Uri, tunnel: bool) -> Result<Wire, WireError> {
        let Hop::Proxy(proxy) = &self.hop else {
            let stream = connect(self.direct, target)
                .await
                .map_err(|error| WireError::of(&error))?;
            return Ok(Wire::to_server(MaybeHttpsStream::Http(stream)));
        };
        let at = address_of(proxy)?;
        let reached = connect(self.proxy, at.clone())
            .await
            .map_err(|_| fault(proxy, ProxyFault::Silent))?;
        let relays = !tunnel && matches!(proxy.kind, ProxyKind::Http | ProxyKind::Https);
        if relays {
            return Ok(Wire {
                stream: reached,
                relayed: true,
            });
        }
        through(proxy, at, Given(Some(reached)), target)
            .await
            .map(Wire::to_server)
            .map_err(|why| fault(proxy, why))
    }
}

async fn through(
    proxy: &Proxy,
    at: Uri,
    reached: Given,
    target: Uri,
) -> Result<Reached, ProxyFault> {
    let login = proxy.login.clone();
    match proxy.kind {
        ProxyKind::Http | ProxyKind::Https => {
            let mut tunnel = Tunnel::new(at, reached);
            if let Some(login) = login {
                tunnel = tunnel.with_auth(basic(&login).ok_or(ProxyFault::WantsLogin)?);
            }
            connect(tunnel, target)
                .await
                .map_err(|error| refusal(&error))
        },
        ProxyKind::Socks4 => connect(SocksV4::new(at, reached), target)
            .await
            .map_err(|error| refusal(&error)),
        ProxyKind::Socks5 => {
            let mut socks = SocksV5::new(at, reached);
            if let Some(login) = login {
                socks = socks.with_auth(login.user, login.password);
            }
            connect(socks, target)
                .await
                .map_err(|error| refusal(&error))
        },
    }
}

async fn connect<C: Service<Uri>>(mut connector: C, target: Uri) -> Result<C::Response, C::Error> {
    std::future::poll_fn(|cx| connector.poll_ready(cx)).await?;
    connector.call(target).await
}

fn fault(proxy: &Proxy, why: ProxyFault) -> WireError {
    WireError::Proxy(proxy.to_string(), why)
}

fn refusal(error: &impl fmt::Debug) -> ProxyFault {
    let said = format!("{error:?}");
    let about_login = said.contains("ProxyAuthRequired") || said.contains("Auth(");
    match about_login {
        true => ProxyFault::WantsLogin,
        false => ProxyFault::Refused,
    }
}

fn address_of(proxy: &Proxy) -> Result<Uri, WireError> {
    let scheme = match proxy.kind {
        ProxyKind::Https => "https",
        ProxyKind::Http | ProxyKind::Socks4 | ProxyKind::Socks5 => "http",
    };
    format!("{scheme}://{proxy}/")
        .parse()
        .map_err(|_| fault(proxy, ProxyFault::Silent))
}

pub(crate) fn basic(login: &Login) -> Option<HeaderValue> {
    let pair = format!("{}:{}", login.user, login.password);
    let coded = base64::engine::general_purpose::STANDARD.encode(pair);
    let mut value = HeaderValue::from_str(&format!("Basic {coded}")).ok()?;
    value.set_sensitive(true);
    Some(value)
}

impl Service<Uri> for Dial {
    type Response = Wire;
    type Error = WireError;
    type Future = Opening;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), WireError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, target: Uri) -> Self::Future {
        let tunnel = target.scheme() == Some(&http::uri::Scheme::HTTPS);
        Box::pin(self.clone().open(target, tunnel))
    }
}

struct Given(Option<Reached>);

impl Service<Uri> for Given {
    type Response = Reached;
    type Error = io::Error;
    type Future = Ready<io::Result<Reached>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, _proxy: Uri) -> Self::Future {
        let reached = self.0.take();
        ready(reached.ok_or_else(|| io::ErrorKind::NotConnected.into()))
    }
}

#[derive(Clone)]
pub(crate) struct Names(Option<Arc<dyn NameFinder>>);

impl Service<Name> for Names {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = WireError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, WireError>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), WireError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let names = self.0.clone();
        Box::pin(async move {
            let found = addresses(names.as_deref(), name.as_str()).await?;
            let found: Vec<_> = found.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect();
            Ok(found.into_iter())
        })
    }
}

pub(crate) async fn addresses(
    names: Option<&dyn NameFinder>,
    host: &str,
) -> Result<Vec<IpAddr>, WireError> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(address) = bare.parse() {
        return Ok(vec![address]);
    }
    let found = match names {
        Some(names) if !is_local_name(host) => names.addresses(host).await?,
        _ => ask_system(host).await.unwrap_or_default(),
    };
    match found.is_empty() {
        true => Err(WireError::NoAddress(host.to_owned())),
        false => Ok(found),
    }
}

pub(crate) async fn ask_system(host: &str) -> io::Result<Vec<IpAddr>> {
    let found = tokio::net::lookup_host((host, 0)).await?;
    Ok(found.map(|address| address.ip()).collect())
}

pub struct Wire {
    stream: Reached,
    relayed: bool,
}

impl Wire {
    fn to_server(stream: Reached) -> Self {
        Self {
            stream,
            relayed: false,
        }
    }
}

impl fmt::Debug for Wire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Wire")
            .field("relayed", &self.relayed)
            .finish_non_exhaustive()
    }
}

impl Connection for Wire {
    fn connected(&self) -> Connected {
        self.stream.connected().proxy(self.relayed)
    }
}

impl hyper::rt::Read for Wire {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl hyper::rt::Write for Wire {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, bufs)
    }
}
