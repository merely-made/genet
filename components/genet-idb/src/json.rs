/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! JSON over UTF-16 code units, for the structured-clone record the binding
//! hands across. JS strings may hold lone surrogates, which `JSON.stringify`
//! escapes as `\uD800`; a UTF-8 JSON reader rejects those, so this one keeps
//! strings as code units. Output is code units too, ready for a DOMString.

/// A JSON value with UTF-16 strings. Object members keep their order.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(Vec<u16>),
    Array(Vec<Json>),
    Object(Vec<(Vec<u16>, Json)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonError(pub usize);

impl Json {
    /// # Errors
    ///
    /// The offset of the first unit that is not JSON.
    pub fn parse(text: &[u16]) -> Result<Json, JsonError> {
        let mut parser = Parser { text, at: 0 };
        let value = parser.value(0)?;
        parser.space();
        if parser.at != text.len() {
            return Err(JsonError(parser.at));
        }
        Ok(value)
    }

    pub fn write(&self, out: &mut Vec<u16>) {
        match self {
            Json::Null => push_ascii(out, "null"),
            Json::Bool(true) => push_ascii(out, "true"),
            Json::Bool(false) => push_ascii(out, "false"),
            Json::Number(n) if n.is_finite() => push_ascii(out, &format!("{n}")),
            Json::Number(_) => push_ascii(out, "null"),
            Json::String(units) => write_string(out, units),
            Json::Array(items) => {
                out.push(u16::from(b'['));
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(u16::from(b','));
                    }
                    item.write(out);
                }
                out.push(u16::from(b']'));
            },
            Json::Object(members) => {
                out.push(u16::from(b'{'));
                for (i, (name, value)) in members.iter().enumerate() {
                    if i > 0 {
                        out.push(u16::from(b','));
                    }
                    write_string(out, name);
                    out.push(u16::from(b':'));
                    value.write(out);
                }
                out.push(u16::from(b'}'));
            },
        }
    }

    pub fn to_units(&self) -> Vec<u16> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    /// The member named `name` of an object.
    pub fn get(&self, name: &str) -> Option<&Json> {
        let Json::Object(members) = self else {
            return None;
        };
        members
            .iter()
            .find(|(key, _)| key.iter().copied().eq(name.encode_utf16()))
            .map(|(_, v)| v)
    }
}

fn push_ascii(out: &mut Vec<u16>, text: &str) {
    out.extend(text.bytes().map(u16::from));
}

/// Well-formed output, as `JSON.stringify` writes it: a lone surrogate is
/// escaped, so an engine whose `JSON.parse` wants valid UTF-16 accepts it.
fn write_string(out: &mut Vec<u16>, units: &[u16]) {
    out.push(u16::from(b'"'));
    let mut i = 0;
    while i < units.len() {
        let unit = units[i];
        match unit {
            0x22 => push_ascii(out, "\\\""),
            0x5C => push_ascii(out, "\\\\"),
            0..=0x1F => push_ascii(out, &format!("\\u{unit:04x}")),
            0xD800..=0xDBFF if matches!(units.get(i + 1), Some(0xDC00..=0xDFFF)) => {
                out.extend_from_slice(&units[i..i + 2]);
                i += 1;
            },
            0xD800..=0xDFFF => push_ascii(out, &format!("\\u{unit:04x}")),
            _ => out.push(unit),
        }
        i += 1;
    }
    out.push(u16::from(b'"'));
}

/// Nesting cap: deeper input is rejected rather than overflowing the stack.
const MAX_DEPTH: usize = 512;

struct Parser<'a> {
    text: &'a [u16],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u16> {
        self.text.get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(0x20 | 0x09 | 0x0A | 0x0D)) {
            self.at += 1;
        }
    }

    fn expect(&mut self, unit: u8) -> Result<(), JsonError> {
        if self.peek() == Some(u16::from(unit)) {
            self.at += 1;
            Ok(())
        } else {
            Err(JsonError(self.at))
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, JsonError> {
        for byte in word.bytes() {
            self.expect(byte)?;
        }
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        if depth > MAX_DEPTH {
            return Err(JsonError(self.at));
        }
        self.space();
        match self.peek().ok_or(JsonError(self.at))? {
            0x6E => self.literal("null", Json::Null),
            0x74 => self.literal("true", Json::Bool(true)),
            0x66 => self.literal("false", Json::Bool(false)),
            0x22 => self.string().map(Json::String),
            0x5B => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.peek() == Some(u16::from(b']')) {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.space();
                    if self.peek() == Some(u16::from(b',')) {
                        self.at += 1;
                    } else {
                        self.expect(b']')?;
                        return Ok(Json::Array(items));
                    }
                }
            },
            0x7B => {
                self.at += 1;
                let mut members = Vec::new();
                self.space();
                if self.peek() == Some(u16::from(b'}')) {
                    self.at += 1;
                    return Ok(Json::Object(members));
                }
                loop {
                    self.space();
                    let name = self.string()?;
                    self.space();
                    self.expect(b':')?;
                    members.push((name, self.value(depth + 1)?));
                    self.space();
                    if self.peek() == Some(u16::from(b',')) {
                        self.at += 1;
                    } else {
                        self.expect(b'}')?;
                        return Ok(Json::Object(members));
                    }
                }
            },
            _ => self.number(),
        }
    }

    fn string(&mut self) -> Result<Vec<u16>, JsonError> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            let unit = self.peek().ok_or(JsonError(self.at))?;
            self.at += 1;
            match unit {
                0x22 => return Ok(out),
                0x5C => {
                    let escape = self.peek().ok_or(JsonError(self.at))?;
                    self.at += 1;
                    out.push(match escape {
                        0x22 | 0x5C | 0x2F => escape,
                        0x62 => 0x08,
                        0x66 => 0x0C,
                        0x6E => 0x0A,
                        0x72 => 0x0D,
                        0x74 => 0x09,
                        0x75 => self.hex4()?,
                        _ => return Err(JsonError(self.at)),
                    });
                },
                0..=0x1F => return Err(JsonError(self.at)),
                _ => out.push(unit),
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, JsonError> {
        let mut value = 0u16;
        for _ in 0..4 {
            let unit = self.peek().ok_or(JsonError(self.at))?;
            let digit = char::from_u32(u32::from(unit))
                .and_then(|c| c.to_digit(16))
                .ok_or(JsonError(self.at))?;
            value = value * 16 + digit as u16;
            self.at += 1;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.at;
        while matches!(self.peek(), Some(u) if u < 0x80 && b"+-.0123456789eE".contains(&(u as u8)))
        {
            self.at += 1;
        }
        let text: String = self.text[start..self.at]
            .iter()
            .map(|&u| char::from(u as u8))
            .collect();
        text.parse::<f64>()
            .map(Json::Number)
            .map_err(|_| JsonError(start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn round_trips_lone_surrogates_and_escapes() {
        let source = units(r#"{"a":[1,-2.5e-3,true,null,"x\ud800\"\\\n"],"b":{}}"#);
        let value = Json::parse(&source).unwrap();
        let Some(Json::Array(items)) = value.get("a") else {
            panic!("array")
        };
        assert_eq!(items[4], Json::String(vec![0x78, 0xD800, 0x22, 0x5C, 0x0A]));
        assert_eq!(Json::parse(&value.to_units()).unwrap(), value);
    }

    #[test]
    fn output_is_well_formed_utf16() {
        let pair = Json::String(vec![0xD834, 0xDD1E, 0xDC00, 0xD800]).to_units();
        let text = String::from_utf16(&pair).expect("well-formed");
        assert_eq!(text, "\"\u{1D11E}\\udc00\\ud800\"");
    }

    #[test]
    fn rejects_garbage_and_depth() {
        assert!(Json::parse(&units("[1,")).is_err());
        assert!(Json::parse(&units("{\"a\" 1}")).is_err());
        assert!(Json::parse(&units("1 2")).is_err());
        let deep = "[".repeat(MAX_DEPTH + 2);
        assert!(Json::parse(&units(&deep)).is_err());
    }
}
