use std::collections::{HashMap, HashSet};

use html5ever::{LocalName, Namespace, Prefix, QualName, ns};

use super::syntax::{Fault, is_name_start};

#[derive(Debug, Default)]
pub(super) struct Namespaces {
    bindings: HashMap<String, Vec<Namespace>>,
    declared: Vec<String>,
    marks: Vec<usize>,
}

fn split(name: &str) -> Result<(Option<&str>, &str), Fault> {
    let Some((prefix, local)) = name.split_once(':') else {
        return Ok((None, name));
    };
    if prefix.is_empty() || local.contains(':') || !local.starts_with(is_name_start) {
        return Err(format!("`{name}` is not a qualified name").into());
    }
    Ok((Some(prefix), local))
}

fn declared_prefix(name: &str) -> Option<Option<&str>> {
    if name == "xmlns" {
        Some(None)
    } else {
        name.strip_prefix("xmlns:").map(Some)
    }
}

impl Namespaces {
    pub(super) fn bind(&mut self, prefix: Option<&str>, namespace: &str) -> Result<(), Fault> {
        let is_xml = namespace == &*ns!(xml);
        match prefix {
            Some("xml") if is_xml => return Ok(()),
            Some("xml") => {
                return Err("the prefix `xml` cannot be bound to another namespace".into());
            },
            Some("xmlns") => return Err("the prefix `xmlns` cannot be declared".into()),
            Some(prefix) if namespace.is_empty() => {
                return Err(format!("the prefix `{prefix}` cannot be undeclared").into());
            },
            _ if is_xml || namespace == &*ns!(xmlns) => {
                return Err("a reserved namespace cannot be bound".into());
            },
            _ => {},
        }
        let prefix = prefix.unwrap_or_default().to_owned();
        self.bindings
            .entry(prefix.clone())
            .or_default()
            .push(Namespace::from(namespace));
        self.declared.push(prefix);
        Ok(())
    }

    pub(super) fn enter(&mut self, attributes: &[(String, String)]) -> Result<(), Fault> {
        self.marks.push(self.declared.len());
        for (name, value) in attributes {
            if let Some(prefix) = declared_prefix(name) {
                if let Some(prefix) = prefix {
                    split(prefix)?;
                }
                self.bind(prefix, value)?;
            }
        }
        Ok(())
    }

    pub(super) fn leave(&mut self) {
        let mark = self.marks.pop().unwrap_or_default();
        for prefix in self.declared.drain(mark..) {
            if let Some(shadowed) = self.bindings.get_mut(&prefix) {
                shadowed.pop();
            }
        }
    }

    fn lookup(&self, prefix: Option<&str>) -> Option<Namespace> {
        match prefix {
            Some("xml") => Some(ns!(xml)),
            Some("xmlns") => Some(ns!(xmlns)),
            _ => self
                .bindings
                .get(prefix.unwrap_or_default())
                .and_then(|bound| bound.last().cloned()),
        }
    }

    pub(super) fn element(&self, name: &str) -> Result<QualName, Fault> {
        let (prefix, local) = split(name)?;
        if prefix == Some("xmlns") {
            return Err("an element cannot use the prefix `xmlns`".into());
        }
        let namespace = match (self.lookup(prefix), prefix) {
            (Some(namespace), _) => namespace,
            (None, None) => ns!(),
            (None, Some(prefix)) => return Err(undeclared(prefix)),
        };
        Ok(qualified(prefix, namespace, local))
    }

    pub(super) fn attributes(
        &self,
        attributes: Vec<(String, String)>,
    ) -> Result<Vec<(QualName, String)>, Fault> {
        let mut prefixed = HashSet::new();
        attributes
            .into_iter()
            .map(|(name, value)| {
                if name == "xmlns" {
                    return Ok((qualified(None, ns!(xmlns), &name), value));
                }
                let (prefix, local) = split(&name)?;
                let Some(prefix) = prefix else {
                    return Ok((qualified(None, ns!(), local), value));
                };
                let namespace = self
                    .lookup(Some(prefix))
                    .ok_or_else(|| undeclared(prefix))?;
                let resolved = qualified(Some(prefix), namespace, local);
                if !prefixed.insert((resolved.ns.clone(), resolved.local.clone())) {
                    return Err(format!("the attribute `{name}` is repeated").into());
                }
                Ok((resolved, value))
            })
            .collect()
    }
}

fn undeclared(prefix: &str) -> Fault {
    format!("the prefix `{prefix}` is not declared").into()
}

fn qualified(prefix: Option<&str>, namespace: Namespace, local: &str) -> QualName {
    QualName::new(prefix.map(Prefix::from), namespace, LocalName::from(local))
}
