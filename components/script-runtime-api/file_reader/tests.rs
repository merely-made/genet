// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Reader controls independent of testharness, including IDB storage and
//! a detached method operating on a live transaction in another realm.

use crate::{NoScriptLoader, Runtime, SharedClock};
use script_engine_api::ScriptEngine;

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, script: &str, expected: &str) {
    rt.eval(
        r#"
        var log = [];
        for (const key of ['__fileReaderPackage','__streamsFetch','__finishStreamsClone',
                           '__formsPrivate','__idbPrivate','__hostTask']) {
          if (key in globalThis) throw new Error('Exposed private bridge: ' + key);
        }
        function errorOf(f) { try { f(); } catch(e) { return e.name; } return 'no error'; }
        "#,
    )
    .unwrap();
    rt.eval(script).unwrap();
    rt.run_event_loop(128).unwrap();
    let actual = rt.eval("log.join('|')").unwrap();
    assert_eq!(rt.value_to_string(&actual).unwrap(), expected);
}

fn abort_in_progress<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    check(
        &mut rt,
        r#"
        const r = new FileReader();
        const text = new Blob([new Uint8Array([128])],
          {type:'text/plain; ext=";charset=ascii"; charset="windows-1252"; charset=utf8'});
        r.onprogress = () => {
          log.push('progress');
          r.onprogress = null;
          r.abort();
          log.push(r.readyState);
        };
        r.onabort = () => {
          log.push('abort');
          r.readAsText(text);
          // A private snapshot, even if the page interposes during the read.
          String.prototype.toLowerCase = () => { throw new Error('interposed'); };
          RegExp.prototype.exec = () => { throw new Error('interposed'); };
        };
        r.onload = () => log.push(r.result.charCodeAt(0));
        r.onloadend = () => log.push('end');
        r.readAsText(new Blob(['canceled']));
        "#,
        "progress|abort|1|8364|end",
    );
}

fn borrowed_methods<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://files.test/").unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    check(
        &mut rt,
        r#"
        const frame = document.createElement('iframe');
        frame.onload = () => {
          const win = frame.contentWindow, read = win.FileReader.prototype.readAsArrayBuffer;
          const blob = new win.Blob(['x']);
          frame.remove();
          const reader = new FileReader();
          log.push(errorOf(() => read.call(Object.create(reader),blob)));
          reader.onload = e => log.push(e instanceof ProgressEvent,
            reader.result instanceof ArrayBuffer,new Uint8Array(reader.result)[0]);
          read.call(reader,blob);
        };
        document.body.append(frame);
        "#,
        "TypeError|true|true|120",
    );
}

fn lifecycle<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    check(
        &mut rt,
        r#"
        const r = new FileReader(), blob = new Blob(['a']);
        log.push(typeof FileReaderSync, r instanceof EventTarget);
        log.push(errorOf(() => r.readAsText(Object.create(Blob.prototype))));
        log.push(errorOf(() => FileReader.prototype.readAsText.call({},blob)));
        r.onabort = () => log.push('abort',r.readyState,r.result === null);
        r.onloadend = () => log.push('end',r.result);
        r.onloadstart = e => log.push('start',e.isTrusted,e.target === r);
        r.onprogress = e => log.push(e instanceof ProgressEvent,e.loaded,e.total);
        r.onload = () => {
          log.push('load',r.result);
          if (r.result === 'a') Promise.resolve().then(() => r.readAsText(new Blob([])));
        };
        r.abort();
        r.readAsText(new Blob(['canceled']));
        log.push(r.readyState,errorOf(() => r.readAsText(blob)));
        r.abort();
        log.push('after');
        r.readAsText(blob);
        Promise.resolve().then(() => log.push('microtask'));
        "#,
        concat!(
            "undefined|true|TypeError|TypeError|1|InvalidStateError|abort|2|true|end||",
            "after|microtask|start|true|true|true|1|1|load|a|start|true|true|load||end|"
        ),
    );
}

fn worker_reads<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new_worker(SharedClock::process()).unwrap();
    check(
        &mut rt,
        r#"
        const sync = new FileReaderSync(), r = new FileReader();
        const file = new File([new Uint8Array([0,255])],'x',{type:'text/plain',lastModified:42});
        const value = structuredClone({file, alias:file});
        const f = value.file;
        log.push(f === value.alias, f.name, f.lastModified, f.type);
        const bytes = new Uint8Array(sync.readAsArrayBuffer(f));
        bytes[1] = 0;
        Object.defineProperty(f,'type',{get(){throw new Error('unexpected getter')}});
        log.push(sync.readAsBinaryString(f).charCodeAt(1),sync.readAsDataURL(f));
        const text = new Blob([new Uint8Array([128])],{type:'text/plain; charset="windows-1252"'});
        log.push(sync.readAsText(text,'unknown').charCodeAt(0),sync.readAsText(text,'utf8').charCodeAt(0));
        log.push(sync.readAsText(new Blob([new Uint8Array([254,255,0,97])]),'ascii'));
        log.push(errorOf(() => sync.readAsText({})));
        r.onload = () => log.push(r.result);
        r.readAsDataURL(new Blob());
        "#,
        concat!(
            "true|x|42|text/plain|255|data:text/plain;base64,AP8=|8364|65533|a|TypeError|",
            "data:application/octet-stream;base64,"
        ),
    );
}

fn retired_store<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://idb.test/").unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    check(
        &mut rt,
        r#"
        const frame = document.createElement('iframe');
        frame.onload = () => {
          let store;
          const open = frame.contentWindow.indexedDB.open('retired',1);
          open.onupgradeneeded = () => { store = open.result.createObjectStore('closed'); };
          open.onsuccess = () => {
            open.result.close();
            frame.remove();
            setTimeout(() => {
              const get = IDBObjectStore.prototype.get;
              log.push(errorOf(() => get.call(store,1)));
            },0);
          };
        };
        document.body.append(frame);
        "#,
        "TransactionInactiveError",
    );
}

fn storage<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://idb.test/").unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    check(
        &mut rt,
        r#"
        const frame = document.createElement('iframe');
        frame.onload = () => {
          const other = frame.contentWindow;
          const put = other.IDBObjectStore.prototype.put, get = other.IDBObjectStore.prototype.get;
          const range = other.IDBKeyRange.only(new Uint8Array([7]));
          frame.remove();
          const open = indexedDB.open('readers', 1);
          open.onupgradeneeded = () => {
            const store = open.result.createObjectStore('files');
            const index = store.createIndex('idx','name');
            log.push(errorOf(() => get.call(index,1)));
            log.push(errorOf(() => get.call(Object.create(store),1)));
            const file = new File(['blob'],'x',{lastModified:123});
            const key = new DataView(new Uint8Array([4,7,6]).buffer,1,1);
            store.put = () => { throw new Error('interposed'); };
            put.call(store,{file, again:file},key);
          };
          open.onsuccess = () => {
            const db = open.result;
            const tx = db.transaction('files');
            const store = tx.objectStore('files');
            log.push(errorOf(() => put.call(store,{},1)));
            const req = get.call(store,range);
            log.push(req instanceof IDBRequest,req.source === store,req.transaction === tx);
            req.onsuccess = () => {
              const v = req.result;
              log.push(v.file === v.again,v.file.name,v.file.lastModified);
              const reader = new FileReader();
              // Completion from a different task source need not race the
              // FileReader delivery in any particular order.
              reader.onloadend = () => { log[10] = reader.result; };
              reader.readAsText(v.file);
            };
            tx.oncomplete = () => {
              log[9] = errorOf(() => get.call(store,range));
              db.close();
            };
          };
        };
        document.body.append(frame);
        "#,
        "TypeError|TypeError|ReadOnlyError|true|true|true|true|x|123|TransactionInactiveError|blob",
    );
}

macro_rules! cases {
    ($engine:ty) => {
        #[test]
        fn abort_and_read_again() {
            lifecycle::<$engine>();
        }
        #[test]
        fn abort_and_restart_during_progress() {
            abort_in_progress::<$engine>();
        }
        #[test]
        fn borrowed_reader_uses_owners_queue() {
            borrowed_methods::<$engine>();
        }
        #[test]
        fn worker_reads_cloned_files() {
            worker_reads::<$engine>();
        }
        #[test]
        fn detached_methods_keep_the_receiver_and_read_stored_file() {
            storage::<$engine>();
        }
        #[test]
        fn retained_store_does_not_reactivate_a_finished_transaction() {
            retired_store::<$engine>();
        }
    };
}

mod bole {
    use super::*;
    cases!(script_engine_boa::BoaEngine);
}

#[cfg(not(target_arch = "wasm32"))]
mod vano {
    use super::*;
    cases!(script_engine_nova::NovaEngine);
}
