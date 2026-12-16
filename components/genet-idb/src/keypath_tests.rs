/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

fn u(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn record(text: &str) -> CloneRecord {
    CloneRecord::from_units(&u(text)).expect("record")
}

fn path(text: &str) -> KeyPath {
    KeyPath::String(u(text))
}

#[test]
fn validity() {
    for ok in ["", "a", "a.b", "$x._y", "\u{3B1}", "a\u{200C}b", "if"] {
        assert!(path(ok).is_valid(), "{ok:?}");
    }
    for bad in [" ", "a.", ".a", "a..b", "1", "a-b", "a b", "\u{200C}a"] {
        assert!(!path(bad).is_valid(), "{bad:?}");
    }
    assert!(!KeyPath::String(vec![0xD800]).is_valid());
    assert!(!KeyPath::Sequence(vec![]).is_valid());
    assert!(KeyPath::Sequence(vec![u("a"), u("")]).is_valid());
}

// { id: 3, name: "x", tags: ["a", "b", "a"], nested: { when: Date(5) }, hole: [1, , 2] }
const RECORD: &str = r#"{"r":["r",0],"h":[
  {"t":"O","p":[["id",["d",3]],["name",["s","x"]],["tags",["r",1]],["nested",["r",2]],["hole",["r",4]],["u",["u"]]]},
  {"t":"A","n":3,"p":[["0",["s","a"]],["1",["s","b"]],["2",["s","a"]]]},
  {"t":"O","p":[["when",["r",3]]]},
  {"t":"D","v":5},
  {"t":"A","n":3,"p":[["0",["d",1]],["2",["d",2]]]}
]}"#;

#[test]
fn extracts_keys() {
    let r = record(RECORD);
    assert_eq!(extract(&r, &path("id")), Extracted::Key(Key::Number(3.0)));
    assert_eq!(
        extract(&r, &path("name.length")),
        Extracted::Key(Key::Number(1.0))
    );
    assert_eq!(
        extract(&r, &path("tags.length")),
        Extracted::Key(Key::Number(3.0))
    );
    assert_eq!(
        extract(&r, &path("nested.when")),
        Extracted::Key(Key::Date(5.0))
    );
    assert_eq!(extract(&r, &path("missing")), Extracted::Failure);
    assert_eq!(extract(&r, &path("u")), Extracted::Failure);
    assert_eq!(extract(&r, &path("id.x")), Extracted::Failure);
    assert_eq!(extract(&r, &path("nested")), Extracted::Invalid);
    assert_eq!(extract(&r, &path("hole")), Extracted::Invalid);
    let both = KeyPath::Sequence(vec![u("id"), u("name")]);
    assert_eq!(
        extract(&r, &both),
        Extracted::Key(Key::Array(vec![Key::Number(3.0), Key::String(u("x"))]))
    );
}

#[test]
fn multi_entry_dedupes_and_skips_invalid() {
    let r = record(RECORD);
    assert_eq!(
        index_keys(&r, &path("tags"), true),
        vec![Key::String(u("a")), Key::String(u("b"))]
    );
    assert_eq!(
        index_keys(&r, &path("hole"), true),
        vec![Key::Number(1.0), Key::Number(2.0)]
    );
    assert_eq!(index_keys(&r, &path("tags"), false).len(), 1);
    assert!(index_keys(&r, &path("missing"), true).is_empty());
}

#[test]
fn binary_views() {
    // AQID is [1, 2, 3]; a Uint8Array at offset 1, length 2.
    let r = record(
        r#"{"r":["r",0],"h":[{"t":"TV","k":"Uint8Array","o":1,"l":2,"buf":["r",1]},{"t":"AB","b":"AQID"}]}"#,
    );
    assert_eq!(
        extract(&r, &KeyPath::String(vec![])),
        Extracted::Key(Key::Binary(vec![2, 3]))
    );
}

#[test]
fn injects_generated_keys() {
    let mut r = record(r#"{"r":["r",0],"h":[{"t":"O","p":[]}]}"#);
    assert!(can_inject(&r, &u("a.b.c")));
    assert!(inject(&mut r, &u("a.b.c"), 7.0));
    assert_eq!(
        extract(&r, &path("a.b.c")),
        Extracted::Key(Key::Number(7.0))
    );

    let primitive = record(r#"{"r":["d",1],"h":[]}"#);
    assert!(!can_inject(&primitive, &u("id")));
    let through_string = record(r#"{"r":["r",0],"h":[{"t":"O","p":[["a",["s","x"]]]}]}"#);
    assert!(!can_inject(&through_string, &u("a.b")));
    let date = record(r#"{"r":["r",0],"h":[{"t":"D","v":1}]}"#);
    assert!(!can_inject(&date, &u("id")));
}

/// An array met twice in one key is invalid, as the spec's `seen` (never
/// emptied) and `keys.js` have it; a long array is read in one pass.
#[test]
fn repeated_arrays_are_invalid_and_long_arrays_are_linear() {
    let twice = record(
        r#"{"r":["r",0],"h":[
          {"t":"O","p":[["k",["r",1]]]},
          {"t":"A","n":2,"p":[["0",["r",2]],["1",["r",2]]]},
          {"t":"A","n":1,"p":[["0",["d",1]]]}
        ]}"#,
    );
    assert_eq!(extract(&twice, &path("k")), Extracted::Invalid);

    let n = 50_000;
    let items: Vec<String> = (0..n).map(|i| format!(r#"["{i}",["d",{i}]]"#)).collect();
    let long = record(&format!(
        r#"{{"r":["r",0],"h":[{{"t":"O","p":[["k",["r",1]]]}},{{"t":"A","n":{n},"p":[{}]}}]}}"#,
        items.join(",")
    ));
    let started = std::time::Instant::now();
    let Extracted::Key(Key::Array(keys)) = extract(&long, &path("k")) else {
        panic!("not an array key");
    };
    assert_eq!(keys.len(), n);
    assert_eq!(index_keys(&long, &path("k"), true).len(), n);
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
}
