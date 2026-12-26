use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt};
use genet_wire::WireError;
use url::Url;

pub type BodyStream = Pin<Box<dyn Stream<Item = io::Result<Bytes>> + Send>>;

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: ResponseBody,
    pub url_list: Vec<Url>,
    pub response_type: ResponseType,
    pub cache_state: CacheState,
    pub internal: Option<Internal>,
    pub filtered: Option<Url>,
    pub unreached: Option<WireError>,
    pub(crate) referrer: Option<Url>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Internal {
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheState {
    #[default]
    None,
    Local,
    Validated,
}

impl Response {
    pub(crate) fn new(
        status: u16,
        headers: Vec<(String, String)>,
        body: ResponseBody,
        url_list: Vec<Url>,
        response_type: ResponseType,
    ) -> Self {
        Self {
            status,
            headers,
            body,
            url_list,
            response_type,
            cache_state: CacheState::None,
            internal: None,
            filtered: None,
            unreached: None,
            referrer: None,
        }
    }

    pub fn shown_referrer(&self) -> String {
        self.referrer
            .as_ref()
            .map(Url::to_string)
            .unwrap_or_default()
    }

    pub fn network_error() -> Self {
        Self::new(
            0,
            Vec::new(),
            ResponseBody::empty(),
            Vec::new(),
            ResponseType::Error,
        )
    }

    pub(crate) fn filtered(url: Url) -> Self {
        Self {
            filtered: Some(url),
            ..Self::network_error()
        }
    }

    pub(crate) fn unreached(why: WireError) -> Self {
        Self {
            unreached: Some(why),
            ..Self::network_error()
        }
    }

    pub fn internal_status(&self) -> u16 {
        self.internal
            .as_ref()
            .map_or(self.status, |held| held.status)
    }

    pub fn internal_headers(&self) -> &[(String, String)] {
        self.internal
            .as_ref()
            .map_or(&self.headers, |held| &held.headers)
    }

    pub fn is_network_error(&self) -> bool {
        self.response_type == ResponseType::Error
    }

    pub async fn bytes(self) -> io::Result<Bytes> {
        self.body.bytes().await
    }
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("url_list", &self.url_list)
            .field("response_type", &self.response_type)
            .field("cache_state", &self.cache_state)
            .field("unreached", &self.unreached)
            .field("body", &"<stream>")
            .finish()
    }
}

pub struct ResponseBody {
    inner: BodyStream,
}

impl ResponseBody {
    pub(crate) fn new(inner: BodyStream) -> Self {
        Self { inner }
    }

    pub(crate) fn empty() -> Self {
        Self {
            inner: Box::pin(futures_util::stream::empty()),
        }
    }

    pub(crate) fn from_bytes(data: Bytes) -> Self {
        if data.is_empty() {
            return Self::empty();
        }
        Self {
            inner: Box::pin(futures_util::stream::once(async move {
                Ok::<_, io::Error>(data)
            })),
        }
    }

    pub async fn bytes(mut self) -> io::Result<Bytes> {
        let mut buf = BytesMut::new();
        while let Some(chunk) = self.inner.next().await {
            buf.extend_from_slice(&chunk?);
        }
        Ok(buf.freeze())
    }

    pub async fn next_chunk(&mut self) -> Option<io::Result<Bytes>> {
        self.inner.next().await
    }
}

impl Stream for ResponseBody {
    type Item = io::Result<Bytes>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseType {
    Basic,
    Cors,
    Opaque,
    OpaqueRedirect,
    Error,
}
