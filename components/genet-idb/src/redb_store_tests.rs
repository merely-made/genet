/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::path::PathBuf;

use super::*;
use crate::IdbService;
use crate::json::Json;

/// A fresh file under the temp dir, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("genet-idb-{tag}-{}.redb", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Scratch(path)
    }

    fn service(&self) -> IdbService {
        IdbService::new(Box::new(RedbProvider::open(&self.0).expect("redb")))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn u(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn call(service: &IdbService, agent: u64, key: &str, command: &str) -> Json {
    Json::parse(&service.call(agent, key, &u(command))).expect("reply")
}

fn num(json: &Json, field: &str) -> u64 {
    match json.get(field) {
        Some(Json::Number(n)) => *n as u64,
        other => panic!("{field}: {other:?}"),
    }
}

fn first_event(reply: &Json) -> &Json {
    let Some(Json::Array(events)) = reply.get("ev") else {
        panic!("no events: {reply:?}");
    };
    &events[0]
}

const RECORD: &str = r#"{"r":["r",0],"h":[{"t":"O","p":[["id",["d",7]]]}]}"#;
const KEY_7: &str = r#""\u0010À\u001c\u0000\u0000\u0000\u0000\u0000\u0000""#;

/// Create a database with one record in `key`, committed; returns nothing.
fn create_with_record(service: &IdbService, key: &str, name: &str) {
    let agent = service.attach();
    let reply = call(service, agent, key, &format!(r#"{{"op":"open","name":"{name}","version":1,"req":1}}"#));
    let upgrade = first_event(&reply);
    let (db, txn) = (num(upgrade, "db"), num(upgrade, "txn"));
    let store = call(service, agent, key, &format!(
        r#"{{"op":"createStore","db":{db},"txn":{txn},"name":"s","keyPath":"id"}}"#
    ));
    let store = num(&store, "ok");
    call(service, agent, key, &format!(
        r#"{{"op":"put","db":{db},"txn":{txn},"store":{store},"value":{RECORD}}}"#
    ));
    call(service, agent, key, &format!(r#"{{"op":"finish","db":{db},"txn":{txn},"commit":true}}"#));
    service.detach(agent);
}

/// Open `name` in `key` and count the records of store 1, or the version
/// event if the database was new.
fn reopen(service: &IdbService, key: &str, name: &str) -> (String, u64) {
    let agent = service.attach();
    let reply = call(service, agent, key, &format!(r#"{{"op":"open","name":"{name}","req":1}}"#));
    let event = first_event(&reply);
    let kind = match event.get("t") {
        Some(Json::String(t)) => String::from_utf16_lossy(t),
        _ => String::new(),
    };
    if kind != "opened" {
        service.detach(agent);
        return (kind, 0);
    }
    let (db, conn) = (num(event, "db"), num(event, "conn"));
    let begin = call(service, agent, key, &format!(r#"{{"op":"begin","db":{db},"conn":{conn},"stores":[1]}}"#));
    let txn = num(&begin, "ok");
    let count = call(service, agent, key, &format!(r#"{{"op":"count","db":{db},"txn":{txn},"store":1}}"#));
    let got = call(service, agent, key, &format!(
        r#"{{"op":"get","db":{db},"txn":{txn},"store":1,"range":{{"lo":{KEY_7},"hi":{KEY_7}}}}}"#
    ));
    assert!(matches!(got.get("ok"), Some(Json::Object(_))), "{got:?}");
    service.detach(agent);
    (kind, num(&count, "ok"))
}

#[test]
fn committed_data_survives_a_restart_and_stays_in_its_storage_key() {
    let scratch = Scratch::new("restart");
    create_with_record(&scratch.service(), "https://a.test", "db");
    // A new service over the same file is a restarted browser.
    let service = scratch.service();
    assert_eq!(reopen(&service, "https://a.test", "db"), ("opened".into(), 1));
    let agent = service.attach();
    let listed = call(&service, agent, "https://a.test", r#"{"op":"databases"}"#);
    assert_eq!(
        listed.get("ok"),
        Some(&Json::Array(vec![crate::wire::object(vec![
            ("name", Json::String(u("db"))),
            ("version", Json::Number(1.0)),
        ])]))
    );
    // Another storage key sees no database of that name.
    let other = call(&service, agent, "https://b.test", r#"{"op":"databases"}"#);
    assert_eq!(other.get("ok"), Some(&Json::Array(Vec::new())));
    let (kind, _) = reopen(&service, "https://b.test", "db");
    assert_eq!(kind, "upgrade");
}

#[test]
fn an_aborted_first_upgrade_and_a_deleted_database_leave_nothing() {
    let scratch = Scratch::new("abort");
    let service = scratch.service();
    let agent = service.attach();
    let reply = call(&service, agent, "k", r#"{"op":"open","name":"gone","version":1,"req":1}"#);
    let upgrade = first_event(&reply);
    let (db, txn) = (num(upgrade, "db"), num(upgrade, "txn"));
    call(&service, agent, "k", &format!(r#"{{"op":"finish","db":{db},"txn":{txn},"commit":false}}"#));
    create_with_record(&service, "k", "deleted");
    call(&service, agent, "k", r#"{"op":"delete","name":"deleted","req":2}"#);
    drop(service);

    let mut provider = RedbProvider::open(&scratch.0).expect("redb");
    assert!(provider.names("k").expect("names").is_empty());
}
