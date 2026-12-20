use crate::fetch::{FetchOutcome, FetchRequest};
use crate::{HostState, SharedHost};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

struct Entry {
    bytes: Arc<[u8]>,
    mime: String,
}

#[derive(Clone, Default)]
pub(crate) struct BlobUrlStore(Arc<Mutex<HashMap<String, Entry>>>);

impl BlobUrlStore {
    fn insert(&self, url: String, entry: Entry) {
        if let Ok(mut map) = self.0.lock() {
            map.insert(url, entry);
        }
    }

    fn remove(&self, url: &str) {
        if let Ok(mut map) = self.0.lock() {
            map.remove(url);
        }
    }

    pub(crate) fn resolve(&self, request: &FetchRequest) -> Option<FetchOutcome> {
        if !request.url.get(..5)?.eq_ignore_ascii_case("blob:") {
            return None;
        }
        let key = request.url.split('#').next().unwrap_or_default();
        let found = self
            .0
            .lock()
            .ok()
            .and_then(|map| map.get(key).map(|e| (Arc::clone(&e.bytes), e.mime.clone())));
        let Some((bytes, mime)) = found.filter(|_| request.method.eq_ignore_ascii_case("GET"))
        else {
            return Some(FetchOutcome::network_error());
        };
        let mut headers = vec![("content-length".to_owned(), bytes.len().to_string())];
        if !mime.is_empty() {
            headers.insert(0, ("content-type".to_owned(), mime));
        }
        Some(FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "basic".to_owned(),
            url: request.url.clone(),
            redirected: false,
            headers,
            body: bytes.to_vec(),
        })
    }
}

fn host<C: CallCx + ?Sized>(cx: &C) -> Option<SharedHost> {
    cx.host_data()?.downcast::<RefCell<HostState>>().ok()
}

fn origin(host: &HostState) -> String {
    host.base_url
        .as_deref()
        .and_then(|base| url::Url::parse(base).ok())
        .map(|base| base.origin().ascii_serialization())
        .unwrap_or_else(|| "null".to_owned())
}

fn uuid<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<String> {
    let mut b = [0u8; 16];
    if !crate::crypto::fill_random::<E>(cx, &mut b) {
        return None;
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: Vec<String> = b.iter().map(|x| format!("{x:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        hex[0..4].concat(),
        hex[4..6].concat(),
        hex[6..8].concat(),
        hex[8..10].concat(),
        hex[10..16].concat()
    ))
}

struct Create;
impl<E: ScriptEngine> NativeFn<E> for Create {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let bytes = {
            let value = cx.arg(0);
            cx.copy_byte_array(&value)?
        };
        let mime = {
            let value = cx.arg(1);
            cx.value_to_string(&value)?
        };
        let host = host(cx).ok_or_else(|| cx.error("Blob URL store is unavailable"))?;
        let id = uuid::<E>(cx).ok_or_else(|| cx.error("No random source for a blob URL"))?;
        let (store, url) = {
            let h = host.borrow();
            (h.blob_urls.clone(), format!("blob:{}/{id}", origin(&h)))
        };
        store.insert(
            url.clone(),
            Entry {
                bytes: bytes.into(),
                mime,
            },
        );
        cx.make_string(&url)
    }
}

struct Revoke;
impl<E: ScriptEngine> NativeFn<E> for Revoke {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let url = {
            let value = cx.arg(0);
            cx.value_to_string(&value)?
        };
        if let Some(host) = host(cx) {
            let h = host.borrow();
            let prefix = format!("blob:{}/", origin(&h));
            if url.starts_with(&prefix) {
                h.blob_urls.remove(&url);
            }
        }
        Ok(cx.undefined())
    }
}

const BOOTSTRAP: &str = r#"
(function() {
  'use strict';
  var create = globalThis.__blobUrlCreate, revoke = globalThis.__blobUrlRevoke;
  delete globalThis.__blobUrlCreate;
  delete globalThis.__blobUrlRevoke;
  var FormOps = globalThis.__formsPrivate, Url = globalThis.URL;
  if (!FormOps || typeof Url !== 'function') return;
  function needs(args, name) {
    if (args.length < 1) throw new TypeError(name + ': 1 argument required, but only 0 present.');
  }
  function method(name, fn) {
    Object.defineProperty(Url, name, { configurable: true, enumerable: true, writable: true, value: fn });
  }
  method('createObjectURL', function createObjectURL(obj) {
    needs(arguments, "Failed to execute 'createObjectURL' on 'URL'");
    var record;
    try { record = FormOps.blob(obj); } catch (e) {
      throw new TypeError("Failed to execute 'createObjectURL' on 'URL': parameter 1 is not of type 'Blob'.");
    }
    return create(new Uint8Array(record.bytes), String(record.type));
  });
  method('revokeObjectURL', function revokeObjectURL(url) {
    needs(arguments, "Failed to execute 'revokeObjectURL' on 'URL'");
    revoke(String(url));
  });
})();
"#;

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Create>("__blobUrlCreate", 2)?;
    engine.set_function::<Revoke>("__blobUrlRevoke", 1)?;
    engine.eval(BOOTSTRAP).map(|_| ())
}
