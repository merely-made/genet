use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::XmlLimits;
use super::syntax::{
    Cursor, Fault, Reference, check_chars, collapse_spaces, is_name_char, is_space,
};

const HTML_ENTITY_PUBLIC_IDS: &[&str] = &[
    "-//W3C//DTD XHTML 1.0 Transitional//EN",
    "-//W3C//DTD XHTML 1.1//EN",
    "-//W3C//DTD XHTML 1.0 Strict//EN",
    "-//W3C//DTD XHTML 1.0 Frameset//EN",
    "-//W3C//DTD XHTML Basic 1.0//EN",
    "-//W3C//DTD XHTML 1.1 plus MathML 2.0//EN",
    "-//W3C//DTD XHTML 1.1 plus MathML 2.0 plus SVG 1.1//EN",
    "-//W3C//DTD MathML 2.0//EN",
    "-//WAPFORUM//DTD XHTML Mobile 1.0//EN",
    "-//WAPFORUM//DTD XHTML Mobile 1.1//EN",
    "-//WAPFORUM//DTD XHTML Mobile 1.2//EN",
];

const ATTRIBUTE_PUNCTUATION: usize = 4;

#[derive(Clone, Debug)]
enum Entity {
    Internal(Rc<str>),
    External,
    Unparsed,
}

#[derive(Debug, Default)]
struct AttributeRules {
    tokenized: HashMap<String, bool>,
    defaults: Vec<(String, String)>,
}

pub(super) enum Replacement {
    Markup(Rc<str>),
    Characters(String),
    Unread,
    Undeclared,
}

pub(super) struct ExternalId {
    pub(super) public_id: String,
    pub(super) system_id: String,
}

#[derive(Debug, Default)]
pub(super) struct Dtd {
    limits: XmlLimits,
    general: HashMap<String, Entity>,
    parameter: HashMap<String, Entity>,
    attributes: HashMap<String, AttributeRules>,
    html_entities: bool,
    unread_subset: bool,
    unread_parameter: bool,
    standalone: bool,
    expanded: usize,
    undeclared: Option<String>,
}

impl Dtd {
    pub(super) fn new(limits: XmlLimits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    pub(super) fn set_standalone(&mut self) {
        self.standalone = true;
    }

    pub(super) fn doctype(&mut self, cursor: &mut Cursor) -> Result<(String, ExternalId), Fault> {
        cursor.require_space()?;
        let name = cursor.name()?;
        let spaced = cursor.space();
        let mut id = ExternalId {
            public_id: String::new(),
            system_id: String::new(),
        };
        if spaced && (cursor.starts("SYSTEM") || cursor.starts("PUBLIC")) {
            id = external_id(cursor)?;
            self.unread_subset = true;
            self.html_entities = HTML_ENTITY_PUBLIC_IDS.contains(&id.public_id.as_str());
            cursor.space();
        }
        if cursor.eat("[") {
            self.subset(cursor, 0)?;
            cursor.space();
        }
        cursor.expect(">")?;
        Ok((name, id))
    }

    pub(super) fn resolve(&self, name: &str) -> Result<Replacement, Fault> {
        let predefined = match name {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "apos" => "'",
            "quot" => "\"",
            _ => "",
        };
        if !predefined.is_empty() {
            return Ok(Replacement::Characters(predefined.to_owned()));
        }
        match self.general.get(name) {
            Some(Entity::Internal(text)) => return Ok(Replacement::Markup(text.clone())),
            Some(Entity::External) => return Ok(Replacement::Unread),
            Some(Entity::Unparsed) => {
                return Err(
                    format!("the entity `{name}` is not text and cannot be used here").into(),
                );
            },
            None => {},
        }
        if self.html_entities
            && let Some(characters) = html_entity(name)
        {
            return Ok(Replacement::Characters(characters));
        }
        if (self.unread_subset || self.unread_parameter) && !self.standalone {
            return Ok(Replacement::Undeclared);
        }
        Err(format!("the entity `{name}` is not declared").into())
    }

    pub(super) fn charge(&mut self, depth: usize, length: usize) -> Result<(), Fault> {
        self.expanded = self.expanded.saturating_add(length);
        if depth > self.limits.entity_depth || self.expanded > self.limits.expanded_bytes {
            return Err(
                "the document type declaration expands the document beyond the allowed size".into(),
            );
        }
        Ok(())
    }

    pub(super) fn take_undeclared(&mut self) -> Option<String> {
        self.undeclared.take()
    }

    pub(super) fn attribute_value(&mut self, raw: &str) -> Result<String, Fault> {
        let mut value = String::with_capacity(raw.len());
        self.expand_attribute(raw, &mut value, &mut Vec::new())?;
        Ok(value)
    }

    fn expand_attribute(
        &mut self,
        raw: &str,
        value: &mut String,
        trail: &mut Vec<String>,
    ) -> Result<(), Fault> {
        let mut cursor = Cursor::new(raw);
        while !cursor.at_end() {
            let plain = cursor.take_while(|c| c != '&' && c != '<');
            value.extend(plain.chars().map(|c| if is_space(c) { ' ' } else { c }));
            if cursor.starts("<") {
                return Err("`<` is not allowed in an attribute value".into());
            }
            if !cursor.starts("&") {
                continue;
            }
            let name = match cursor.reference()? {
                Reference::Character(c) => {
                    value.push(c);
                    continue;
                },
                Reference::Entity(name) => name,
            };
            match self.resolve(&name)? {
                Replacement::Characters(characters) => value.push_str(&characters),
                Replacement::Markup(text) => {
                    if trail.contains(&name) {
                        return Err(format!("the entity `{name}` contains itself").into());
                    }
                    trail.push(name);
                    self.charge(trail.len(), text.len())?;
                    self.expand_attribute(&text, value, trail)?;
                    trail.pop();
                },
                Replacement::Unread => {
                    return Err(format!(
                        "the external entity `{name}` cannot be used in an attribute value"
                    )
                    .into());
                },
                Replacement::Undeclared => {
                    self.undeclared.get_or_insert(name);
                },
            }
        }
        Ok(())
    }

    pub(super) fn complete_attributes(
        &mut self,
        element: &str,
        attributes: &mut Vec<(String, String)>,
    ) -> Result<(), Fault> {
        let Some(rules) = self.attributes.get(element) else {
            return Ok(());
        };
        for (name, value) in attributes.iter_mut() {
            if rules
                .tokenized
                .get(name)
                .is_some_and(|tokenized| *tokenized)
            {
                *value = collapse_spaces(value);
            }
        }
        let written: HashSet<String> = attributes.iter().map(|(name, _)| name.clone()).collect();
        let missing = rules
            .defaults
            .iter()
            .filter(|(name, _)| !written.contains(name));
        let start = attributes.len();
        attributes.extend(missing.cloned());
        let added = attributes[start..]
            .iter()
            .map(|(name, value)| name.len() + value.len() + ATTRIBUTE_PUNCTUATION)
            .sum();
        self.charge(0, added)
    }

    fn subset(&mut self, cursor: &mut Cursor, depth: usize) -> Result<(), Fault> {
        loop {
            cursor.space();
            if depth > 0 && cursor.at_end() || depth == 0 && cursor.eat("]") {
                return Ok(());
            } else if cursor.eat("%") {
                let name = cursor.uncoloned_name()?;
                cursor.expect(";")?;
                self.parameter_reference(&name, depth + 1)?;
            } else if cursor.eat("<!--") {
                cursor.comment()?;
            } else if cursor.eat("<?") {
                cursor.processing_instruction()?;
            } else if cursor.eat("<!ENTITY") {
                self.entity(cursor)?;
            } else if cursor.eat("<!ATTLIST") {
                self.attribute_list(cursor)?;
            } else if cursor.eat("<!ELEMENT") {
                element_declaration(cursor)?;
            } else if cursor.eat("<!NOTATION") {
                notation(cursor)?;
            } else if cursor.at_end() {
                return Err("the document type declaration is never closed".into());
            } else {
                return Err("a markup declaration is required here".into());
            }
        }
    }

    fn records_declarations(&self) -> bool {
        self.standalone || !self.unread_parameter
    }

    fn parameter_reference(&mut self, name: &str, depth: usize) -> Result<(), Fault> {
        match self.parameter.get(name).cloned() {
            Some(Entity::Internal(text)) => {
                self.charge(depth, text.len())?;
                self.subset(&mut Cursor::new(text), depth)
            },
            Some(_) => {
                self.unread_parameter = true;
                Ok(())
            },
            None if self.unread_parameter || self.unread_subset => {
                self.unread_parameter = true;
                Ok(())
            },
            None => Err(format!("the parameter entity `{name}` is not declared").into()),
        }
    }

    fn entity(&mut self, cursor: &mut Cursor) -> Result<(), Fault> {
        cursor.require_space()?;
        let parameter = cursor.eat("%");
        if parameter {
            cursor.require_space()?;
        }
        let name = cursor.uncoloned_name()?;
        cursor.require_space()?;
        let entity = if cursor.starts("\"") || cursor.starts("'") {
            Entity::Internal(entity_value(&cursor.literal()?)?.into())
        } else {
            external_id(cursor)?;
            let spaced = cursor.space();
            if !parameter && spaced && cursor.eat("NDATA") {
                cursor.require_space()?;
                cursor.uncoloned_name()?;
                Entity::Unparsed
            } else {
                Entity::External
            }
        };
        cursor.space();
        cursor.expect(">")?;
        if self.records_declarations() {
            let table = if parameter {
                &mut self.parameter
            } else {
                &mut self.general
            };
            table.entry(name).or_insert(entity);
        }
        Ok(())
    }

    fn attribute_list(&mut self, cursor: &mut Cursor) -> Result<(), Fault> {
        cursor.require_space()?;
        let element = cursor.name()?;
        loop {
            let spaced = cursor.space();
            if cursor.eat(">") {
                return Ok(());
            }
            if !spaced {
                return Err("white space is required before an attribute definition".into());
            }
            let name = cursor.name()?;
            cursor.require_space()?;
            let tokenized = attribute_type(cursor)?;
            cursor.require_space()?;
            let default = if cursor.eat("#REQUIRED") || cursor.eat("#IMPLIED") {
                None
            } else {
                if cursor.eat("#FIXED") {
                    cursor.require_space()?;
                }
                let raw = cursor.literal()?;
                let value = self.attribute_value(&raw)?;
                Some(if tokenized {
                    collapse_spaces(&value)
                } else {
                    value
                })
            };
            if self.records_declarations() {
                let rules = self.attributes.entry(element.clone()).or_default();
                if let Entry::Vacant(rule) = rules.tokenized.entry(name.clone()) {
                    rule.insert(tokenized);
                    rules.defaults.extend(default.map(|value| (name, value)));
                }
            }
        }
    }
}

fn html_entity(name: &str) -> Option<String> {
    let &(first, second) = html5ever::data::NAMED_ENTITIES.get(&format!("{name};"))?;
    let characters: String = [first, second]
        .into_iter()
        .filter(|code| *code != 0)
        .filter_map(char::from_u32)
        .collect();
    (!characters.is_empty()).then_some(characters)
}

fn external_id(cursor: &mut Cursor) -> Result<ExternalId, Fault> {
    let public_id = if cursor.eat("PUBLIC") {
        cursor.require_space()?;
        let id = public_literal(cursor)?;
        cursor.require_space()?;
        id
    } else {
        cursor.expect("SYSTEM")?;
        cursor.require_space()?;
        String::new()
    };
    Ok(ExternalId {
        public_id,
        system_id: cursor.literal()?,
    })
}

fn public_literal(cursor: &mut Cursor) -> Result<String, Fault> {
    let id = cursor.literal()?;
    let allowed = |c: char| {
        matches!(c, ' ' | '\r' | '\n')
            || c.is_ascii_alphanumeric()
            || "-'()+,./:=?;!*#@$_%".contains(c)
    };
    if !id.chars().all(allowed) {
        return Err("a public identifier contains a character that is not allowed".into());
    }
    Ok(collapse_spaces(&id.replace(['\r', '\n'], " ")))
}

fn entity_value(raw: &str) -> Result<String, Fault> {
    let mut cursor = Cursor::new(raw);
    let mut value = String::with_capacity(raw.len());
    while !cursor.at_end() {
        value.push_str(cursor.take_while(|c| c != '&' && c != '%'));
        if cursor.starts("%") {
            return Err("a parameter entity cannot be used inside a declaration here".into());
        }
        if cursor.starts("&") {
            match cursor.reference()? {
                Reference::Character(c) => value.push(c),
                Reference::Entity(name) => value.extend(["&", &name, ";"]),
            }
        }
    }
    check_chars(&value)?;
    Ok(value)
}

fn attribute_type(cursor: &mut Cursor) -> Result<bool, Fault> {
    if cursor.eat("CDATA") {
        return Ok(false);
    }
    let named = [
        "IDREFS", "IDREF", "ID", "ENTITIES", "ENTITY", "NMTOKENS", "NMTOKEN",
    ];
    if named.into_iter().any(|kind| cursor.eat(kind)) {
        return Ok(true);
    }
    let notation = cursor.eat("NOTATION");
    if notation {
        cursor.require_space()?;
    }
    cursor.expect("(")?;
    loop {
        cursor.space();
        if notation {
            cursor.uncoloned_name()?;
        } else if cursor.take_while(is_name_char).is_empty() {
            return Err("an attribute type lists an empty choice".into());
        }
        cursor.space();
        if cursor.eat(")") {
            return Ok(true);
        }
        cursor.expect("|")?;
    }
}

fn notation(cursor: &mut Cursor) -> Result<(), Fault> {
    cursor.require_space()?;
    cursor.uncoloned_name()?;
    cursor.require_space()?;
    if cursor.eat("PUBLIC") {
        cursor.require_space()?;
        public_literal(cursor)?;
        if cursor.space() && !cursor.starts(">") {
            cursor.literal()?;
        }
    } else {
        external_id(cursor)?;
    }
    cursor.space();
    cursor.expect(">")
}

fn element_declaration(cursor: &mut Cursor) -> Result<(), Fault> {
    cursor.require_space()?;
    cursor.name()?;
    cursor.require_space()?;
    if !cursor.eat("EMPTY") && !cursor.eat("ANY") {
        cursor.expect("(")?;
        cursor.space();
        if cursor.eat("#PCDATA") {
            mixed_content(cursor)?;
        } else {
            element_content(cursor)?;
        }
    }
    cursor.space();
    cursor.expect(">")
}

fn mixed_content(cursor: &mut Cursor) -> Result<(), Fault> {
    let mut names = 0;
    loop {
        cursor.space();
        if cursor.eat(")") {
            return if names > 0 {
                cursor.expect("*")
            } else {
                cursor.eat("*");
                Ok(())
            };
        }
        cursor.expect("|")?;
        cursor.space();
        cursor.name()?;
        names += 1;
    }
}

fn element_content(cursor: &mut Cursor) -> Result<(), Fault> {
    let mut separators: Vec<Option<char>> = vec![None];
    while !separators.is_empty() {
        cursor.space();
        if cursor.eat("(") {
            separators.push(None);
            continue;
        }
        cursor.name()?;
        occurrence(cursor);
        while let Some(separator) = separators.last_mut() {
            cursor.space();
            if cursor.eat(")") {
                separators.pop();
                occurrence(cursor);
                continue;
            }
            let found = if cursor.eat("|") {
                '|'
            } else {
                cursor.expect(",")?;
                ','
            };
            if separator.is_some_and(|expected| expected != found) {
                return Err("a content model mixes `|` and `,` in one group".into());
            }
            *separator = Some(found);
            break;
        }
    }
    Ok(())
}

fn occurrence(cursor: &mut Cursor) {
    let _ = cursor.eat("?") || cursor.eat("*") || cursor.eat("+");
}
