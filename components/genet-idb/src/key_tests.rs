/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

/// xorshift64*: deterministic keys without a test dependency.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn float(&mut self) -> f64 {
        const SPECIAL: [f64; 9] = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MIN_POSITIVE,
            f64::MAX,
            -f64::MAX,
        ];
        if self.below(3) == 0 {
            return SPECIAL[self.below(SPECIAL.len() as u64) as usize];
        }
        let value = f64::from_bits(self.next());
        if value.is_nan() { 0.5 } else { value }
    }

    fn key(&mut self, depth: u32) -> Key {
        // Units drawn from the edges: the escapes, surrogates and the top.
        const UNITS: [u16; 9] = [0, 1, 2, 0x61, 0xFF, 0x100, 0xD800, 0xDFFF, 0xFFFF];
        let kinds = if depth >= 3 { 4 } else { 5 };
        match self.below(kinds) {
            0 => Key::Number(self.float()),
            1 => Key::Date(self.float()),
            2 => Key::String(
                (0..self.below(4))
                    .map(|_| UNITS[self.below(UNITS.len() as u64) as usize])
                    .collect(),
            ),
            3 => Key::Binary(
                (0..self.below(4))
                    .map(|_| [0u8, 1, 2, 0xFF][self.below(4) as usize])
                    .collect(),
            ),
            _ => Key::Array((0..self.below(4)).map(|_| self.key(depth + 1)).collect()),
        }
    }
}

fn s(text: &str) -> Key {
    Key::String(text.encode_utf16().collect())
}

#[test]
fn byte_order_is_key_order() {
    let mut generate = Gen(0x9E37_79B9_7F4A_7C15);
    let keys: Vec<Key> = (0..600).map(|_| generate.key(0)).collect();
    for a in &keys {
        for b in &keys {
            assert_eq!(a.encode().cmp(&b.encode()), a.compare(b), "{a:?} vs {b:?}");
        }
    }
}

#[test]
fn round_trips() {
    let mut generate = Gen(7);
    for _ in 0..2000 {
        let key = generate.key(0);
        let encoded = key.encode();
        let decoded = encoded.decode().expect("decodes");
        assert_eq!(decoded.encode(), encoded, "{key:?}");
        assert_eq!(
            KeyBytes::from_units(
                &encoded
                    .to_latin1()
                    .chars()
                    .map(|c| c as u16)
                    .collect::<Vec<_>>()
            ),
            Some(encoded)
        );
    }
}

#[test]
fn concatenation_orders_by_first_then_second() {
    let mut generate = Gen(99);
    let pairs: Vec<(Key, Key)> = (0..200)
        .map(|_| (generate.key(1), generate.key(1)))
        .collect();
    for (a1, a2) in &pairs {
        for (b1, b2) in &pairs {
            let mut left = a1.encode().0;
            a2.encode_into(&mut left);
            let mut right = b1.encode().0;
            b2.encode_into(&mut right);
            let expected = a1.compare(b1).then(a2.compare(b2));
            assert_eq!(left.cmp(&right), expected);
            let (head, len) = Key::decode_prefix(&left).unwrap();
            assert_eq!(head.encode(), a1.encode());
            assert_eq!(Key::decode(&left[len..]).unwrap().encode(), a2.encode());
        }
    }
}

#[test]
fn spec_type_order() {
    let ordered = [
        Key::Number(f64::INFINITY),
        Key::Date(f64::NEG_INFINITY),
        s(""),
        Key::Binary(vec![]),
        Key::Array(vec![]),
    ];
    for pair in ordered.windows(2) {
        assert!(
            pair[0].encode() < pair[1].encode(),
            "{:?} < {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn spec_value_orders() {
    assert!(s("a").encode() < s("a\0").encode());
    assert!(s("a").encode() < s("b").encode());
    // UTF-16 code-unit order, not code-point order.
    assert!(s("\u{FFFF}").encode() > s("\u{10000}").encode());
    assert!(
        Key::Array(vec![s("a")]).encode() < Key::Array(vec![s("a"), Key::Number(0.0)]).encode()
    );
    assert!(Key::Array(vec![Key::Number(1.0)]).encode() < Key::Array(vec![s("")]).encode());
    assert_eq!(Key::Number(-0.0).encode(), Key::Number(0.0).encode());
    assert!(Key::Number(-1.0).encode() < Key::Number(-0.5).encode());
    assert!(Key::Binary(vec![0]).encode() < Key::Binary(vec![0, 0]).encode());
}

#[test]
fn rejects_malformed() {
    assert_eq!(Key::decode(&[]), Err(DecodeError::Truncated));
    assert_eq!(Key::decode(&[0x7F]), Err(DecodeError::BadTag(0x7F)));
    assert_eq!(
        Key::decode(&[TAG_BINARY, 0x01, 0x09, 0x00]),
        Err(DecodeError::BadEscape)
    );
    assert_eq!(
        Key::decode(&[TAG_STRING, 0x61, 0x00]),
        Err(DecodeError::Truncated)
    );
    assert_eq!(
        Key::decode(&[TAG_BINARY, 0x00, 0x00]),
        Err(DecodeError::Trailing)
    );
    let nan = [TAG_NUMBER, 0xFF, 0xF8, 0, 0, 0, 0, 0, 0];
    assert_eq!(Key::decode(&nan), Err(DecodeError::NotANumber));
}

#[test]
fn nesting_past_the_limit_does_not_decode() {
    let mut deep = Key::Number(0.0);
    for _ in 0..MAX_DEPTH {
        deep = Key::Array(vec![deep]);
    }
    let bytes = deep.encode();
    assert_eq!(Key::decode(&bytes.0), Ok(deep.clone()));
    let deeper = Key::Array(vec![deep]).encode();
    assert_eq!(Key::decode(&deeper.0), Err(DecodeError::TooDeep));
}
