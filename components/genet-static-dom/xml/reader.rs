use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use html5ever::{Attribute, QualName};

use super::doctype::{Dtd, Replacement};
use super::namespaces::Namespaces;
use super::syntax::{Cursor, Fault, Reference, check_chars, is_space};
use super::{XmlError, XmlEvent, XmlLimits};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Start,
    Prolog,
    Content,
    Epilog,
    Done,
}

#[derive(Debug)]
struct Frame {
    cursor: Cursor,
    entity: Option<String>,
    depth: usize,
}

#[derive(Debug)]
pub struct XmlReader {
    frames: Vec<Frame>,
    open: Vec<String>,
    namespaces: Namespaces,
    dtd: Dtd,
    text: String,
    ready: VecDeque<XmlEvent>,
    failure: Option<XmlError>,
    phase: Phase,
    doctype_seen: bool,
    fragment: bool,
    element_depth: usize,
    notice: Option<XmlError>,
}

impl XmlReader {
    pub fn new(source: &str, limits: XmlLimits) -> Self {
        Self::at_phase(source, limits, Phase::Start)
    }

    pub fn fragment<'a>(
        source: &str,
        namespaces: impl IntoIterator<Item = (Option<&'a str>, &'a str)>,
        limits: XmlLimits,
    ) -> Self {
        let mut reader = Self::at_phase(source, limits, Phase::Content);
        reader.fragment = true;
        for (prefix, namespace) in namespaces {
            let _ = reader.namespaces.bind(prefix, namespace);
        }
        reader
    }

    fn at_phase(source: &str, limits: XmlLimits, phase: Phase) -> Self {
        let source = source.strip_prefix('\u{FEFF}').unwrap_or(source);
        let text: Rc<str> = if source.contains('\r') {
            source.replace("\r\n", "\n").replace('\r', "\n").into()
        } else {
            source.into()
        };
        Self {
            frames: vec![Frame {
                cursor: Cursor::new(text),
                entity: None,
                depth: 0,
            }],
            open: Vec::new(),
            namespaces: Namespaces::default(),
            dtd: Dtd::new(limits),
            text: String::new(),
            ready: VecDeque::new(),
            failure: None,
            phase,
            doctype_seen: false,
            fragment: false,
            element_depth: limits.element_depth,
            notice: None,
        }
    }

    pub fn take_notice(&mut self) -> Option<XmlError> {
        self.notice.take()
    }

    fn located(&self, message: String) -> XmlError {
        let read = self.frames[0].cursor.consumed();
        let line_start = read.rfind('\n').map_or(0, |at| at + 1);
        XmlError {
            message,
            line: read.matches('\n').count() + 1,
            column: read[line_start..].chars().count() + 1,
        }
    }

    fn note_undeclared_entity(&mut self, name: &str) {
        if self.notice.is_none() {
            let message = format!("the entity `{name}` is not declared, so it is left out");
            self.notice = Some(self.located(message));
        }
    }

    pub fn next_event(&mut self) -> Result<Option<XmlEvent>, XmlError> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        let message = match self.step() {
            Ok(event) => return Ok(event),
            Err(message) => message,
        };
        self.phase = Phase::Done;
        self.ready.clear();
        let error = self.located(message.into_owned());
        if self.text.is_empty() {
            return Err(error);
        }
        self.failure = Some(error);
        Ok(Some(XmlEvent::Text(std::mem::take(&mut self.text))))
    }

    fn step(&mut self) -> Result<Option<XmlEvent>, Fault> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Ok(Some(event));
            }
            match self.phase {
                Phase::Start => {
                    self.declaration()?;
                    self.phase = Phase::Prolog;
                },
                Phase::Prolog | Phase::Epilog => self.outside_root()?,
                Phase::Content => self.content()?,
                Phase::Done => return Ok(None),
            }
        }
    }

    fn cursor(&mut self) -> &mut Cursor {
        let top = self.frames.len() - 1;
        &mut self.frames[top].cursor
    }

    fn declaration(&mut self) -> Result<(), Fault> {
        let cursor = &mut self.frames[0].cursor;
        if !cursor
            .rest()
            .strip_prefix("<?xml")
            .is_some_and(|rest| rest.starts_with(is_space))
        {
            return Ok(());
        }
        cursor.expect("<?xml")?;
        cursor.require_space()?;
        let version =
            declared_value(cursor, "version")?.ok_or("the XML declaration has no version")?;
        if !version
            .strip_prefix("1.")
            .is_some_and(|minor| !minor.is_empty() && minor.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(format!("the XML version `{version}` is not supported").into());
        }
        let mut spaced = cursor.space();
        if spaced && let Some(encoding) = declared_value(cursor, "encoding")? {
            let valid = encoding.starts_with(|c: char| c.is_ascii_alphabetic())
                && encoding
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
            if !valid {
                return Err(format!("`{encoding}` is not an encoding name").into());
            }
            spaced = cursor.space();
        }
        if spaced && let Some(standalone) = declared_value(cursor, "standalone")? {
            match standalone.as_str() {
                "yes" => self.dtd.set_standalone(),
                "no" => {},
                _ => return Err("standalone must be `yes` or `no`".into()),
            }
            cursor.space();
        }
        cursor.expect("?>")
    }

    fn outside_root(&mut self) -> Result<(), Fault> {
        let prolog = self.phase == Phase::Prolog;
        let cursor = &mut self.frames[0].cursor;
        cursor.space();
        if cursor.at_end() {
            if prolog {
                return Err("the document has no root element".into());
            }
            self.phase = Phase::Done;
        } else if cursor.eat("<!--") {
            let text = cursor.comment()?;
            self.ready.push_back(XmlEvent::Comment(text));
        } else if cursor.eat("<?") {
            let (target, data) = cursor.processing_instruction()?;
            self.ready
                .push_back(XmlEvent::ProcessingInstruction { target, data });
        } else if prolog && !self.doctype_seen && cursor.eat("<!DOCTYPE") {
            self.doctype_seen = true;
            let (name, id) = self.dtd.doctype(cursor)?;
            self.ready.push_back(XmlEvent::Doctype {
                name,
                public_id: id.public_id,
                system_id: id.system_id,
            });
        } else if prolog && cursor.eat("<") {
            self.phase = Phase::Content;
            self.start_tag()?;
        } else {
            return Err("content is not allowed outside the root element".into());
        }
        Ok(())
    }

    fn content(&mut self) -> Result<(), Fault> {
        let nested = self.frames.len() > 1;
        let cursor = self.cursor();
        let plain = cursor.take_while(|c| c != '<' && c != '&');
        if !plain.is_empty() {
            check_chars(plain)?;
            if plain.contains("]]>") {
                return Err("`]]>` is not allowed in text".into());
            }
            let plain = plain.to_owned();
            self.text.push_str(&plain);
            return Ok(());
        }
        if cursor.at_end() && nested {
            return self.leave_entity();
        }
        if cursor.starts("&") {
            return self.content_reference();
        }
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            self.ready.push_back(XmlEvent::Text(text));
            return Ok(());
        }
        let cursor = self.cursor();
        if cursor.at_end() {
            if self.fragment && self.open.is_empty() {
                self.phase = Phase::Done;
                return Ok(());
            }
            let name = self.open.last().map_or("", String::as_str);
            return Err(format!("the element `{name}` is never closed").into());
        }
        if cursor.eat("<!--") {
            let text = cursor.comment()?;
            self.ready.push_back(XmlEvent::Comment(text));
        } else if cursor.eat("<![CDATA[") {
            let text = cursor.until("]]>", "a CDATA section")?;
            self.ready.push_back(XmlEvent::CdataSection(text));
        } else if cursor.eat("<?") {
            let (target, data) = cursor.processing_instruction()?;
            self.ready
                .push_back(XmlEvent::ProcessingInstruction { target, data });
        } else if cursor.eat("</") {
            self.end_tag()?;
        } else {
            cursor.expect("<")?;
            self.start_tag()?;
        }
        Ok(())
    }

    fn content_reference(&mut self) -> Result<(), Fault> {
        let name = match self.cursor().reference()? {
            Reference::Character(c) => {
                self.text.push(c);
                return Ok(());
            },
            Reference::Entity(name) => name,
        };
        match self.dtd.resolve(&name)? {
            Replacement::Characters(characters) => self.text.push_str(&characters),
            Replacement::Unread => {},
            Replacement::Undeclared => self.note_undeclared_entity(&name),
            Replacement::Markup(text) => {
                if self
                    .frames
                    .iter()
                    .any(|frame| frame.entity.as_deref() == Some(&name))
                {
                    return Err(format!("the entity `{name}` contains itself").into());
                }
                self.dtd.charge(self.frames.len(), text.len())?;
                self.frames.push(Frame {
                    cursor: Cursor::new(text),
                    entity: Some(name),
                    depth: self.open.len(),
                });
            },
        }
        Ok(())
    }

    fn leave_entity(&mut self) -> Result<(), Fault> {
        if let Some(frame) = self.frames.pop()
            && frame.depth != self.open.len()
        {
            return Err("an entity opens an element it does not close".into());
        }
        Ok(())
    }

    fn start_tag(&mut self) -> Result<(), Fault> {
        let cursor = self.cursor();
        let name = cursor.name()?;
        let mut written = Vec::new();
        let empty = loop {
            let spaced = cursor.space();
            if cursor.eat(">") {
                break false;
            }
            if cursor.eat("/") {
                cursor.expect(">")?;
                break true;
            }
            if cursor.at_end() {
                return Err(format!("the tag `{name}` is never closed").into());
            }
            if !spaced {
                return Err("white space is required before an attribute".into());
            }
            let attribute = cursor.name()?;
            cursor.space();
            cursor.expect("=")?;
            cursor.space();
            written.push((attribute, cursor.literal()?));
        };
        let mut names = HashSet::with_capacity(written.len());
        if let Some((repeated, _)) = written
            .iter()
            .find(|(name, _)| !names.insert(name.as_str()))
        {
            return Err(format!("the attribute `{repeated}` is repeated").into());
        }
        let mut attributes = written
            .iter()
            .map(|(name, raw)| Ok((name.clone(), self.dtd.attribute_value(raw)?)))
            .collect::<Result<Vec<_>, Fault>>()?;
        if let Some(entity) = self.dtd.take_undeclared() {
            self.note_undeclared_entity(&entity);
        }
        self.dtd.complete_attributes(&name, &mut attributes)?;
        if self.open.len() == self.element_depth {
            return Err(
                format!("elements are nested more than {} deep", self.element_depth).into(),
            );
        }
        self.namespaces.enter(&attributes)?;
        let element = self.namespaces.element(&name)?;
        let attributes = self
            .namespaces
            .attributes(attributes)?
            .into_iter()
            .map(|(name, value): (QualName, String)| Attribute {
                name,
                value: value.into(),
            })
            .collect();
        self.open.push(name);
        self.ready.push_back(XmlEvent::StartElement {
            name: element,
            attributes,
        });
        if empty {
            self.close_element();
        }
        Ok(())
    }

    fn end_tag(&mut self) -> Result<(), Fault> {
        let depth = self.frames[self.frames.len() - 1].depth;
        let cursor = self.cursor();
        let name = cursor.name()?;
        cursor.space();
        cursor.expect(">")?;
        match self.open.last().filter(|_| self.open.len() > depth) {
            Some(open) if *open == name => {
                self.close_element();
                Ok(())
            },
            Some(open) => {
                Err(format!("expected the closing tag `{open}` but found `{name}`").into())
            },
            None => Err(format!("the closing tag `{name}` has no opening tag").into()),
        }
    }

    fn close_element(&mut self) {
        self.open.pop();
        self.namespaces.leave();
        self.ready.push_back(XmlEvent::EndElement);
        if self.open.is_empty() && !self.fragment {
            self.phase = Phase::Epilog;
        }
    }
}

fn declared_value(cursor: &mut Cursor, name: &str) -> Result<Option<String>, Fault> {
    if !cursor.eat(name) {
        return Ok(None);
    }
    cursor.space();
    cursor.expect("=")?;
    cursor.space();
    cursor.literal().map(Some)
}
