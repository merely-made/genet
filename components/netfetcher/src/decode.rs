use async_compression::tokio::bufread::{BrotliDecoder, GzipDecoder, ZlibDecoder, ZstdDecoder};
use futures_util::{StreamExt, stream};
use tokio::io::BufReader;
use tokio_util::io::{ReaderStream, StreamReader};

use crate::response::BodyStream;

const CODECS: [&str; 5] = ["gzip", "x-gzip", "deflate", "br", "zstd"];

pub(crate) fn decode_stream(encoding: Option<&str>, body: BodyStream) -> BodyStream {
    let layers: Vec<String> = encoding
        .unwrap_or_default()
        .split(',')
        .map(|layer| layer.trim().to_ascii_lowercase())
        .filter(|layer| CODECS.contains(&layer.as_str()))
        .collect();
    if layers.is_empty() {
        return body;
    }
    Box::pin(stream::once(decode_unless_empty(layers, body)).flatten())
}

async fn decode_unless_empty(layers: Vec<String>, mut body: BodyStream) -> BodyStream {
    while let Some(chunk) = body.next().await {
        if matches!(&chunk, Ok(bytes) if bytes.is_empty()) {
            continue;
        }
        let whole: BodyStream = Box::pin(stream::iter([chunk]).chain(body));
        return layers
            .iter()
            .rev()
            .fold(whole, |body, layer| wrap(layer, body));
    }
    Box::pin(stream::empty())
}

fn wrap(codec: &str, stream: BodyStream) -> BodyStream {
    match codec {
        "gzip" | "x-gzip" => Box::pin(ReaderStream::new(GzipDecoder::new(BufReader::new(
            StreamReader::new(stream),
        )))),
        "deflate" => Box::pin(ReaderStream::new(ZlibDecoder::new(BufReader::new(
            StreamReader::new(stream),
        )))),
        "br" => Box::pin(ReaderStream::new(BrotliDecoder::new(BufReader::new(
            StreamReader::new(stream),
        )))),
        "zstd" => Box::pin(ReaderStream::new(ZstdDecoder::new(BufReader::new(
            StreamReader::new(stream),
        )))),
        _ => stream,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::{Bytes, BytesMut};
    use futures_util::StreamExt;
    use std::io;

    fn once(data: Vec<u8>) -> BodyStream {
        Box::pin(futures_util::stream::once(async move {
            Ok::<_, io::Error>(Bytes::from(data))
        }))
    }

    async fn collect(mut s: BodyStream) -> Bytes {
        let mut buf = BytesMut::new();
        while let Some(chunk) = s.next().await {
            buf.extend_from_slice(&chunk.unwrap());
        }
        buf.freeze()
    }

    #[tokio::test]
    async fn gzip_stream_round_trips() {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(b"hello stream").unwrap();
        let gz = enc.finish().unwrap();

        let decoded = collect(decode_stream(Some("gzip"), once(gz))).await;
        assert_eq!(decoded.as_ref(), b"hello stream");
    }

    #[tokio::test]
    async fn an_empty_body_stays_empty_whatever_its_encoding_says() {
        for encoding in ["gzip", "deflate", "br", "zstd", "gzip, br"] {
            let none: BodyStream = Box::pin(futures_util::stream::empty());
            assert!(
                collect(decode_stream(Some(encoding), none))
                    .await
                    .is_empty()
            );
            let blank = decode_stream(Some(encoding), once(Vec::new()));
            assert!(collect(blank).await.is_empty(), "{encoding}");
        }
    }

    #[tokio::test]
    async fn no_encoding_is_passthrough() {
        let out = collect(decode_stream(None, once(b"plain".to_vec()))).await;
        assert_eq!(out.as_ref(), b"plain");
    }

    #[tokio::test]
    async fn unknown_and_identity_pass_through() {
        let out = collect(decode_stream(Some("exotic"), once(b"raw".to_vec()))).await;
        assert_eq!(out.as_ref(), b"raw");
        let out = collect(decode_stream(Some("identity"), once(b"raw".to_vec()))).await;
        assert_eq!(out.as_ref(), b"raw");
    }
}
