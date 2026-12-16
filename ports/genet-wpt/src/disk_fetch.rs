// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Disk mode's static file server: `fetch()` and image requests against
//! `http://web-platform.test/` read the tests tree. The `www*` hosts stand in
//! for cross-origin servers: a no-cors request gets an opaque response (its
//! body kept for the user agent), a cors request needs an
//! `Access-Control-Allow-Origin` from a `.headers` sidecar or a
//! `pipe=header(...)`. Server-side handlers (`.py`) stay unreachable.

use std::path::PathBuf;

use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest};

const ORIGIN: &str = "http://web-platform.test";

pub(crate) struct DiskFetch {
    pub(crate) tests_root: PathBuf,
}

struct Target<'a> {
    same_origin: bool,
    path: &'a str,
    query: &'a str,
}

fn target(url: &str) -> Option<Target<'_>> {
    let (scheme, rest) = url.split_once("://")?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path_query) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    let host = host.to_ascii_lowercase();
    if !(host == "web-platform.test" || host.ends_with(".web-platform.test")) {
        return None;
    }
    let same_origin =
        scheme == "http" && host == "web-platform.test" && matches!(port, None | Some("80"));
    let (path, query) = path_query.split_once('?').unwrap_or((path_query, ""));
    Some(Target {
        same_origin,
        path,
        query,
    })
}

/// `pipe=header(Name,Value)|header(...)` from the query string.
fn pipe_headers(query: &str, out: &mut Vec<(String, String)>) {
    for pair in query.split('&') {
        let Some(pipe) = pair.strip_prefix("pipe=") else {
            continue;
        };
        let pipe = pipe
            .replace("%2C", ",")
            .replace("%2c", ",")
            .replace("%7C", "|")
            .replace("%7c", "|");
        for step in pipe.split('|') {
            let Some(args) = step
                .strip_prefix("header(")
                .and_then(|s| s.strip_suffix(')'))
            else {
                continue;
            };
            if let Some((name, value)) = args.split_once(',') {
                out.push((name.trim().to_owned(), value.trim().to_owned()));
            }
        }
    }
}

fn content_type(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "html" | "htm" => "text/html",
        "js" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

impl FetchHandler for DiskFetch {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        let Some(t) = target(&req.url) else {
            return FetchOutcome::network_error();
        };
        if !matches!(req.method.as_str(), "GET" | "HEAD") || t.path.ends_with(".py") {
            return FetchOutcome::network_error();
        }
        if !t.same_origin && req.mode == "same-origin" {
            return FetchOutcome::network_error();
        }
        let decoded = t.path.replace("%20", " ");
        let file = self.tests_root.join(decoded.trim_start_matches('/'));
        let mut headers = Vec::new();
        let (status, status_text, body) = match std::fs::read(&file) {
            Ok(body) if file.is_file() => {
                headers.push(("Content-Type".to_owned(), content_type(t.path).to_owned()));
                let sidecar = file.with_file_name(format!(
                    "{}.headers",
                    file.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                ));
                if let Ok(text) = std::fs::read_to_string(sidecar) {
                    for line in text.lines() {
                        if let Some((n, v)) = line.split_once(':') {
                            headers.push((n.trim().to_owned(), v.trim().to_owned()));
                        }
                    }
                }
                (200, "OK", body)
            },
            _ => (404, "Not Found", Vec::new()),
        };
        pipe_headers(t.query, &mut headers);
        let body = if req.method == "HEAD" {
            Vec::new()
        } else {
            body
        };
        let response_type = if t.same_origin {
            "basic"
        } else if req.mode == "no-cors" {
            // Filtered for script by the runtime; the body stays for the
            // user agent's own consumers (image decoding).
            return FetchOutcome {
                network_error: false,
                status: 0,
                status_text: String::new(),
                response_type: "opaque".to_owned(),
                url: req.url,
                redirected: false,
                headers: Vec::new(),
                body,
            };
        } else {
            let allowed = match header(&headers, "Access-Control-Allow-Origin") {
                Some("*") => req.credentials != "include",
                Some(origin) => origin == ORIGIN,
                None => false,
            };
            if !allowed {
                return FetchOutcome::network_error();
            }
            "cors"
        };
        FetchOutcome {
            network_error: false,
            status,
            status_text: status_text.to_owned(),
            response_type: response_type.to_owned(),
            url: req.url,
            redirected: false,
            headers,
            body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_and_pipes() {
        let t = target("http://web-platform.test/images/red.png?x#y").unwrap();
        assert!(t.same_origin && t.path == "/images/red.png" && t.query == "x");
        assert!(
            !target("http://www1.web-platform.test/a")
                .unwrap()
                .same_origin
        );
        assert!(!target("https://web-platform.test/a").unwrap().same_origin);
        assert!(target("http://example.com/a").is_none());
        let mut h = Vec::new();
        pipe_headers("pipe=header(Access-Control-Allow-Origin,*)", &mut h);
        assert_eq!(
            h,
            [("Access-Control-Allow-Origin".to_owned(), "*".to_owned())]
        );
    }
}
