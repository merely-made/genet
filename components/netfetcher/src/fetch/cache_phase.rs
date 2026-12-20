use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::SystemTime;

use bytes::{Bytes, BytesMut};
use futures_util::Stream;
use url::Url;

use crate::cache::{self, HttpCache, StoredResponse};
use crate::request::CacheMode;
use crate::response::BodyStream;
use crate::{FetchContext, Response};

use super::util::header_val;

pub(super) enum CacheProbe {
    Serve(Response),
    Proceed { revalidate: Option<StoredResponse> },
}

pub(super) fn probe_cache(
    cx: &FetchContext,
    cache_key: Option<&str>,
    mode: CacheMode,
    now: SystemTime,
    url_list: &[Url],
) -> CacheProbe {
    let mut revalidate: Option<StoredResponse> = None;
    if let Some(key) = cache_key {
        if mode != CacheMode::Reload {
            match cx.cache.get(key) {
                Some(entry) => match mode {
                    CacheMode::ForceCache | CacheMode::OnlyIfCached => {
                        return CacheProbe::Serve(cache::to_response(entry, url_list.to_vec()));
                    },
                    CacheMode::NoCache => {
                        if cache::has_validators(&entry) {
                            revalidate = Some(entry);
                        }
                    },
                    _ => {
                        if cache::is_fresh(&entry, now) && !cache::must_revalidate(&entry) {
                            return CacheProbe::Serve(cache::to_response(entry, url_list.to_vec()));
                        }
                        if cache::has_validators(&entry) {
                            revalidate = Some(entry);
                        }
                    },
                },
                None if mode == CacheMode::OnlyIfCached => {
                    return CacheProbe::Serve(Response::network_error());
                },
                None => {},
            }
        }
    }
    CacheProbe::Proceed { revalidate }
}

pub(super) fn over_cache_size_cap(cx: &FetchContext, headers: &[(String, String)]) -> bool {
    header_val(headers, "content-length")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .is_some_and(|len| len > cx.cache_max_body_bytes)
}

pub(super) struct CachingBody {
    pub(super) inner: BodyStream,
    pub(super) acc: BytesMut,
    pub(super) max_body_bytes: u64,
    pub(super) cache: Arc<dyn HttpCache>,
    pub(super) key: String,
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) stored_at: SystemTime,
    pub(super) poisoned: bool,
    pub(super) done: bool,
}

impl Stream for CachingBody {
    type Item = io::Result<Bytes>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.done {
            return Poll::Ready(None);
        }
        match this.inner.as_mut().poll_next(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(Ok(bytes))) => {
                if !this.poisoned {
                    let within_cap = this
                        .acc
                        .len()
                        .checked_add(bytes.len())
                        .and_then(|len| u64::try_from(len).ok())
                        .is_some_and(|len| len <= this.max_body_bytes);
                    if within_cap {
                        this.acc.extend_from_slice(&bytes);
                    } else {
                        this.acc = BytesMut::new();
                        this.poisoned = true;
                    }
                }
                Poll::Ready(Some(Ok(bytes)))
            },
            Poll::Ready(Some(Err(e))) => {
                this.poisoned = true;
                this.acc = BytesMut::new();
                this.done = true;
                Poll::Ready(Some(Err(e)))
            },
            Poll::Ready(None) => {
                this.done = true;
                if !this.poisoned {
                    this.cache.put(
                        &this.key,
                        StoredResponse {
                            status: this.status,
                            headers: std::mem::take(&mut this.headers),
                            body: std::mem::take(&mut this.acc).freeze(),
                            stored_at: this.stored_at,
                        },
                    );
                }
                Poll::Ready(None)
            },
        }
    }
}

pub(super) fn strip_body_encoding_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(k, _)| {
        !k.eq_ignore_ascii_case("content-encoding") && !k.eq_ignore_ascii_case("content-length")
    });
}
