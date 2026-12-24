use std::cell::Cell;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;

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

struct Pipe {
    name: String,
    args: Vec<String>,
}

fn pipes(query: &str) -> Vec<Pipe> {
    let mut pipes = Vec::new();
    for (key, text) in url::form_urlencoded::parse(query.as_bytes()) {
        if key != "pipe" {
            continue;
        }
        let mut chars = text.chars();
        while !chars.as_str().is_empty() {
            let name = chars.by_ref().take_while(|&c| c != '|' && c != '(');
            let name: String = name.collect();
            let mut pipe = Pipe {
                args: Vec::new(),
                name,
            };
            if text[..text.len() - chars.as_str().len()].ends_with('(') {
                let mut arg = String::new();
                loop {
                    match chars.next() {
                        Some('\\') => arg.extend(chars.next()),
                        Some(',') => pipe.args.push(std::mem::take(&mut arg)),
                        Some(')') | None => break,
                        Some(c) => arg.push(c),
                    }
                }
                pipe.args.push(arg);
                chars.next();
            }
            pipes.push(pipe);
        }
    }
    pipes
}

type Headers = Vec<(String, String)>;

fn set_header(headers: &mut Headers, name: &str, value: &str, append: bool) {
    if !append {
        headers.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
    }
    headers.push((name.to_owned(), value.to_owned()));
}

fn apply_pipes(query: &str, headers: &mut Headers, status: &mut u16) {
    for pipe in pipes(query) {
        let mut args = pipe.args.iter().map(|arg| arg.trim());
        match (pipe.name.as_str(), args.next(), args.next(), args.next()) {
            ("header", Some(name), Some(value), append) => {
                let append = append.is_some_and(|append| append.eq_ignore_ascii_case("true"));
                set_header(headers, name, value, append);
            },
            ("status", Some(code), ..) => *status = code.parse().unwrap_or(*status),
            _ => {},
        }
    }
}

fn file_headers(file: &Path) -> Headers {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    ["__dir__.headers".to_owned(), format!("{name}.headers")]
        .into_iter()
        .filter_map(|sidecar| std::fs::read_to_string(file.with_file_name(sidecar)).ok())
        .flat_map(|text| {
            let fields = text.lines().filter_map(|line| line.split_once(':'));
            fields
                .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
                .collect::<Headers>()
        })
        .collect()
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
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "wasm" => "application/wasm",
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
        let (mut status, status_text, body) = match std::fs::read(&file) {
            Ok(body) if file.is_file() => {
                headers = file_headers(&file);
                if header(&headers, "Content-Type").is_none() {
                    set_header(&mut headers, "Content-Type", content_type(t.path), false);
                }
                (200, "OK", body)
            },
            _ => (404, "Not Found", Vec::new()),
        };
        apply_pipes(t.query, &mut headers, &mut status);
        let body = if req.method == "HEAD" {
            Vec::new()
        } else {
            body
        };
        let response_type = if t.same_origin {
            "basic"
        } else if req.mode == "no-cors" {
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

pub(crate) struct LocalFiles {
    pub(crate) unreadable: Rc<Cell<bool>>,
}

impl FetchHandler for LocalFiles {
    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        let path = url::Url::parse(&request.url)
            .ok()
            .and_then(|url| url.to_file_path().ok());
        let Some(path) = path else {
            return FetchOutcome::network_error();
        };
        match std::fs::read(path) {
            Ok(body) => FetchOutcome {
                network_error: false,
                status: 200,
                status_text: "OK".to_owned(),
                response_type: "basic".to_owned(),
                url: request.url,
                redirected: false,
                headers: Vec::new(),
                body,
            },
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    self.unreadable.set(true);
                }
                FetchOutcome::network_error()
            },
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
        let applied = |query: &str| {
            let mut headers = vec![("Content-Type".to_owned(), "text/css".to_owned())];
            let mut status = 200;
            apply_pipes(query, &mut headers, &mut status);
            let headers = headers.into_iter().map(|(name, value)| name + "=" + &value);
            (headers.collect::<Vec<_>>().join(" "), status)
        };
        assert_eq!(
            applied("a=1&pipe=header(Access-Control-Allow-Origin,*)"),
            (
                "Content-Type=text/css Access-Control-Allow-Origin=*".to_owned(),
                200
            )
        );
        assert_eq!(
            applied("pipe=sub%7Cstatus(404)|header(content-type,text%2Fplain)"),
            ("content-type=text/plain".to_owned(), 404)
        );
        assert_eq!(
            applied("pipe=header(Content-Type,)|header(X,a\\,b,True)|trickle(d1)"),
            ("Content-Type= X=a,b".to_owned(), 200)
        );
    }
}
