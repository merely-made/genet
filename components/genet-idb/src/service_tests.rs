/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

fn u(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

struct Agent {
    service: IdbService,
    id: AgentId,
}

impl Agent {
    fn send(&self, command: &str) -> Json {
        Json::parse(&self.service.call(self.id, "https://a.test", &u(command))).unwrap()
    }

    fn ok(&self, command: &str) -> Json {
        let reply = self.send(command);
        assert!(reply.get("err").is_none(), "{command}: {reply:?}");
        reply
    }
}

fn event_types(reply: &Json) -> Vec<String> {
    let Some(Json::Array(events)) = reply.get("ev") else {
        return Vec::new();
    };
    events
        .iter()
        .map(|e| match e.get("t") {
            Some(Json::String(t)) => String::from_utf16_lossy(t),
            _ => String::new(),
        })
        .collect()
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

const RECORD: &str = r#"{"r":["r",0],"h":[{"t":"O","p":[["id",["d",7]],["tag",["s","x"]]]}]}"#;

#[test]
fn open_upgrade_put_get_reopen() {
    let service = IdbService::default();
    let agent = Agent {
        id: service.attach(),
        service: service.clone(),
    };
    let reply = agent.ok(r#"{"op":"open","name":"db","version":1,"req":1}"#);
    assert_eq!(event_types(&reply), ["upgrade"]);
    let upgrade = first_event(&reply);
    let (db, txn) = (num(upgrade, "db"), num(upgrade, "txn"));
    let store = agent.ok(&format!(
        r#"{{"op":"createStore","db":{db},"txn":{txn},"name":"s","keyPath":"id"}}"#
    ));
    let store = num(&store, "ok");
    let put = agent.ok(&format!(
        r#"{{"op":"put","db":{db},"txn":{txn},"store":{store},"value":{RECORD}}}"#
    ));
    assert!(matches!(put.get("ok"), Some(Json::String(_))));
    // A second add of the same key fails with ConstraintError.
    let again = agent.send(&format!(
        r#"{{"op":"put","db":{db},"txn":{txn},"store":{store},"value":{RECORD},"add":true}}"#
    ));
    assert_eq!(again.get("err"), Some(&Json::String(u("ConstraintError"))));
    let done = agent.ok(&format!(
        r#"{{"op":"finish","db":{db},"txn":{txn},"commit":true}}"#
    ));
    assert_eq!(event_types(&done), ["opened"]);
    let conn = num(first_event(&done), "conn");

    let begin = agent.ok(&format!(
        r#"{{"op":"begin","db":{db},"conn":{conn},"stores":[{store}]}}"#
    ));
    assert_eq!(event_types(&begin), ["started"]);
    let read = num(&begin, "ok");
    let got = agent.ok(&format!(
        r#"{{"op":"get","db":{db},"txn":{read},"store":{store},"range":{{"lo":"\u0010À\u001c\u0000\u0000\u0000\u0000\u0000\u0000","hi":"\u0010À\u001c\u0000\u0000\u0000\u0000\u0000\u0000"}}}}"#
    ));
    let value = got.get("ok").unwrap();
    assert_eq!(
        crate::value::CloneRecord::from_json(value)
            .unwrap()
            .to_units(),
        u(RECORD)
    );
    let count = agent.ok(&format!(
        r#"{{"op":"count","db":{db},"txn":{read},"store":{store}}}"#
    ));
    assert_eq!(count.get("ok"), Some(&Json::Number(1.0)));
    agent.ok(&format!(
        r#"{{"op":"finish","db":{db},"txn":{read},"commit":true}}"#
    ));

    let listed = agent.ok(r#"{"op":"databases"}"#);
    assert_eq!(
        listed.get("ok"),
        Some(&Json::Array(vec![object(vec![
            ("name", Json::String(u("db"))),
            ("version", Json::Number(1.0)),
        ])]))
    );
}

#[test]
fn versionchange_reaches_the_other_agent() {
    let service = IdbService::default();
    let a = Agent {
        id: service.attach(),
        service: service.clone(),
    };
    let b = Agent {
        id: service.attach(),
        service: service.clone(),
    };
    let reply = a.ok(r#"{"op":"open","name":"db","version":1,"req":1}"#);
    let upgrade = first_event(&reply);
    let (db, txn) = (num(upgrade, "db"), num(upgrade, "txn"));
    let opened = a.ok(&format!(
        r#"{{"op":"finish","db":{db},"txn":{txn},"commit":true}}"#
    ));
    let conn = num(first_event(&opened), "conn");

    // B asks for version 2; A's connection hears versionchange, B waits.
    let reply = b.ok(r#"{"op":"open","name":"db","version":2,"req":1}"#);
    assert!(event_types(&reply).is_empty());
    let reply = a.ok(r#"{"op":"databases"}"#);
    assert_eq!(event_types(&reply), ["versionchange"]);
    a.ok(&format!(r#"{{"op":"ack","db":{db},"conn":{conn}}}"#));
    let reply = b.ok(r#"{"op":"databases"}"#);
    assert_eq!(event_types(&reply), ["blocked"]);
    a.ok(&format!(r#"{{"op":"close","db":{db},"conn":{conn}}}"#));
    let reply = b.ok(r#"{"op":"databases"}"#);
    assert_eq!(event_types(&reply), ["upgrade"]);
    assert_eq!(num(first_event(&reply), "old"), 1);
}

#[test]
fn malformed_commands_fail_without_panicking() {
    let service = IdbService::default();
    let id = service.attach();
    for command in [
        "",
        "{",
        r#"{"op":"put"}"#,
        r#"{"op":"nope","db":1,"txn":1}"#,
        r#"{"op":"get","db":99,"txn":1}"#,
    ] {
        let reply = Json::parse(&service.call(id, "k", &u(command))).unwrap();
        assert!(reply.get("err").is_some(), "{command}");
    }
}

#[test]
fn other_agents_are_woken_and_a_gone_agent_lets_go() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let service = IdbService::default();
    let woken = Arc::new(AtomicUsize::new(0));
    let counter = woken.clone();
    let a = Agent {
        id: service.attach_with(Some(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }))),
        service: service.clone(),
    };
    let b = Agent {
        id: service.attach(),
        service: service.clone(),
    };
    // A's own events come back in its reply, without a wake.
    let reply = a.ok(r#"{"op":"open","name":"db","version":1,"req":1}"#);
    let upgrade = first_event(&reply);
    let (db, txn) = (num(upgrade, "db"), num(upgrade, "txn"));
    a.ok(&format!(r#"{{"op":"finish","db":{db},"txn":{txn},"commit":true}}"#));
    assert_eq!(woken.load(Ordering::SeqCst), 0);

    // B's open sends versionchange to A: A is woken and polls for it.
    b.ok(r#"{"op":"open","name":"db","version":2,"req":1}"#);
    assert_eq!(woken.load(Ordering::SeqCst), 1);
    assert!(service.pending(a.id));
    let reply = a.ok(r#"{"op":"poll"}"#);
    assert_eq!(event_types(&reply), ["versionchange"]);
    assert!(!service.pending(a.id));

    // A goes away without acknowledging or closing: B's upgrade proceeds.
    service.detach(a.id);
    let reply = b.ok(r#"{"op":"poll"}"#);
    assert_eq!(event_types(&reply), ["upgrade"]);
    let upgrade = first_event(&reply);
    let txn = num(upgrade, "txn");

    // B goes away mid-upgrade: the upgrade aborts and version 1 stands.
    service.detach(b.id);
    let c = Agent {
        id: service.attach(),
        service: service.clone(),
    };
    let reply = c.ok(r#"{"op":"open","name":"db","req":1}"#);
    assert_eq!(event_types(&reply), ["opened"]);
    assert_eq!(num(first_event(&reply), "version"), 1);
    let gone = c.send(&format!(r#"{{"op":"finish","db":{db},"txn":{txn},"commit":true}}"#));
    assert!(gone.get("err").is_some());
}

/// Handles are small integers: a global that guesses another's database,
/// connection, transaction or out-of-scope store is refused.
#[test]
fn guessed_handles_are_refused() {
    let service = IdbService::default();
    let owner = Agent {
        id: service.attach(),
        service: service.clone(),
    };
    let reply = owner.ok(r#"{"op":"open","name":"db","version":1,"req":1}"#);
    let upgrade = first_event(&reply);
    let (db, txn) = (num(upgrade, "db"), num(upgrade, "txn"));
    let s = num(&owner.ok(&format!(r#"{{"op":"createStore","db":{db},"txn":{txn},"name":"s"}}"#)), "ok");
    let t = num(&owner.ok(&format!(r#"{{"op":"createStore","db":{db},"txn":{txn},"name":"t"}}"#)), "ok");
    let done = owner.ok(&format!(r#"{{"op":"finish","db":{db},"txn":{txn},"commit":true}}"#));
    let conn = num(first_event(&done), "conn");
    let read = num(&owner.ok(&format!(r#"{{"op":"begin","db":{db},"conn":{conn},"stores":[{s}]}}"#)), "ok");

    let refused = |reply: Json| assert_eq!(reply.get("err"), Some(&Json::String(u("InvalidStateError"))));
    // Another storage key, even through the same agent.
    let other_key = |command: String| {
        Json::parse(&service.call(owner.id, "https://b.test", &u(&command))).unwrap()
    };
    refused(other_key(format!(r#"{{"op":"count","db":{db},"txn":{read},"store":{s}}}"#)));
    // Another agent of the same key.
    let stranger = Agent { id: service.attach(), service: service.clone() };
    refused(stranger.send(&format!(r#"{{"op":"begin","db":{db},"conn":{conn},"stores":[{s}]}}"#)));
    refused(stranger.send(&format!(r#"{{"op":"count","db":{db},"txn":{read},"store":{s}}}"#)));
    refused(stranger.send(&format!(r#"{{"op":"finish","db":{db},"txn":{read},"commit":false}}"#)));
    refused(stranger.send(&format!(r#"{{"op":"close","db":{db},"conn":{conn}}}"#)));
    // The owner, outside the transaction's scope.
    refused(owner.send(&format!(r#"{{"op":"count","db":{db},"txn":{read},"store":{t}}}"#)));
    owner.ok(&format!(r#"{{"op":"count","db":{db},"txn":{read},"store":{s}}}"#));
    // A connection's own late commands after close() still go through.
    owner.ok(&format!(r#"{{"op":"close","db":{db},"conn":{conn}}}"#));
    owner.ok(&format!(r#"{{"op":"ack","db":{db},"conn":{conn}}}"#));
    // And after the database itself is deleted and its entry gone.
    stranger.ok(r#"{"op":"delete","name":"db","req":9}"#);
    owner.ok(&format!(r#"{{"op":"ack","db":{db},"conn":{conn}}}"#));
}

#[test]
fn transient_keys_never_reach_the_provider() {
    struct Refusing;
    impl Provider for Refusing {
        fn existing(&mut self, _: &str, _: &[u16]) -> Result<Option<Box<dyn Backend>>, Error> {
            Err(Error::Backend("refused".into()))
        }
        fn create(&mut self, _: &str, _: &[u16]) -> Result<Box<dyn Backend>, Error> {
            Err(Error::Backend("refused".into()))
        }
        fn delete(&mut self, _: &str, _: &[u16]) -> Result<(), Error> {
            Err(Error::Backend("refused".into()))
        }
    }
    let service = IdbService::new(Box::new(Refusing));
    let agent = service.attach();
    let open = |key: &str| {
        let command = u(r#"{"op":"open","name":"db","version":1,"req":1}"#);
        event_types(&Json::parse(&service.call(agent, key, &command)).unwrap())
    };
    let transient = format!("https://a.test^top=opaque:0.1{}", crate::TRANSIENT_MARK);
    assert_eq!(open(&transient), ["upgrade"]);
    assert_ne!(open("https://a.test"), ["upgrade"]);
}
