use std::borrow::Cow;
use std::rc::Rc;

pub(super) type Fault = Cow<'static, str>;

pub(super) fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

pub(super) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

pub(super) fn is_name_start(c: char) -> bool {
    matches!(c,
        ':' | '_' | 'A'..='Z' | 'a'..='z'
        | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
        | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}

pub(super) fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c,
            '-' | '.' | '0'..='9' | '\u{B7}'
            | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

pub(super) fn check_chars(text: &str) -> Result<(), Fault> {
    match text.chars().find(|c| !is_char(*c)) {
        Some('\u{FFFF}') => {
            Err("the text is not valid in the document's encoding from here on".into())
        },
        Some(c) => Err(format!("character U+{:04X} is not allowed", c as u32).into()),
        None => Ok(()),
    }
}

pub(super) fn collapse_spaces(value: &str) -> String {
    value
        .split(' ')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug)]
pub(super) struct Cursor {
    text: Rc<str>,
    at: usize,
}

pub(super) enum Reference {
    Character(char),
    Entity(String),
}

impl Cursor {
    pub(super) fn new(text: impl Into<Rc<str>>) -> Self {
        Self {
            text: text.into(),
            at: 0,
        }
    }

    pub(super) fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    pub(super) fn consumed(&self) -> &str {
        &self.text[..self.at]
    }

    pub(super) fn at_end(&self) -> bool {
        self.at == self.text.len()
    }

    pub(super) fn starts(&self, expected: &str) -> bool {
        self.rest().starts_with(expected)
    }

    pub(super) fn eat(&mut self, expected: &str) -> bool {
        let found = self.starts(expected);
        if found {
            self.at += expected.len();
        }
        found
    }

    pub(super) fn expect(&mut self, expected: &str) -> Result<(), Fault> {
        if self.eat(expected) {
            return Ok(());
        }
        Err(match self.rest().chars().next() {
            Some(found) => format!("expected `{expected}` but found `{found}`").into(),
            None => format!("expected `{expected}` but the input ended").into(),
        })
    }

    pub(super) fn space(&mut self) -> bool {
        let taken = self.take_while(is_space).len();
        taken > 0
    }

    pub(super) fn require_space(&mut self) -> Result<(), Fault> {
        if self.space() {
            Ok(())
        } else {
            Err("white space is required here".into())
        }
    }

    pub(super) fn take_while(&mut self, accept: impl Fn(char) -> bool) -> &str {
        let start = self.at;
        let rest = &self.text[start..];
        self.at += rest.find(|c| !accept(c)).unwrap_or(rest.len());
        &self.text[start..self.at]
    }

    pub(super) fn take(&mut self, length: usize) -> &str {
        let start = self.at;
        self.at += length;
        &self.text[start..self.at]
    }

    pub(super) fn name(&mut self) -> Result<String, Fault> {
        if !self.rest().starts_with(is_name_start) {
            return Err("a name is required here".into());
        }
        Ok(self.take_while(is_name_char).to_owned())
    }

    pub(super) fn uncoloned_name(&mut self) -> Result<String, Fault> {
        let name = self.name()?;
        if name.contains(':') {
            return Err(format!("the name `{name}` may not contain a colon").into());
        }
        Ok(name)
    }

    pub(super) fn until(&mut self, end: &str, what: &str) -> Result<String, Fault> {
        let Some(length) = self.rest().find(end) else {
            return Err(format!("{what} is never closed").into());
        };
        let text = self.take(length).to_owned();
        self.at += end.len();
        check_chars(&text)?;
        Ok(text)
    }

    pub(super) fn literal(&mut self) -> Result<String, Fault> {
        let quote = if self.eat("\"") {
            "\""
        } else if self.eat("'") {
            "'"
        } else {
            return Err("a quoted value is required here".into());
        };
        self.until(quote, "a quoted value")
    }

    pub(super) fn comment(&mut self) -> Result<String, Fault> {
        let text = self.until("--", "a comment")?;
        if !self.eat(">") {
            return Err("`--` is not allowed inside a comment".into());
        }
        Ok(text)
    }

    pub(super) fn processing_instruction(&mut self) -> Result<(String, String), Fault> {
        let target = self.uncoloned_name()?;
        if target.eq_ignore_ascii_case("xml") {
            return Err("an XML declaration is only allowed at the start of the document".into());
        }
        if self.eat("?>") {
            return Ok((target, String::new()));
        }
        self.require_space()?;
        Ok((target, self.until("?>", "a processing instruction")?))
    }

    pub(super) fn reference(&mut self) -> Result<Reference, Fault> {
        self.expect("&")?;
        if !self.eat("#") {
            let name = self.uncoloned_name()?;
            self.expect(";")?;
            return Ok(Reference::Entity(name));
        }
        let radix = if self.eat("x") { 16 } else { 10 };
        let digits = self.take_while(|c| c.is_digit(radix)).to_owned();
        self.expect(";")?;
        u32::from_str_radix(&digits, radix)
            .ok()
            .and_then(char::from_u32)
            .filter(|c| is_char(*c))
            .map(Reference::Character)
            .ok_or_else(|| "a character reference names no allowed character".into())
    }
}
