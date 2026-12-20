use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt};
use url::Url;

pub type BodyStream = Pin<Box<dyn Stream<Item = io::Result<Bytes>> + Send>>;

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: ResponseBody,
    pub url_list: Vec<Url>,
    pub response_type: ResponseType,
}

impl Response {
    pub fn network_error() -> Self {
        Self {
            status: 0,
            headers: Vec::new(),
            body: ResponseBody::empty(),
            url_list: Vec::new(),
            response_type: ResponseType::Error,
        }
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
