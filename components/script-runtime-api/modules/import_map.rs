use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use url::Url;

#[derive(Clone, Debug, Default, PartialEq)]
struct Rules(Vec<(String, Option<Url>)>);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ImportMap {
    imports: Rules,
    scopes: Vec<(String, Rules)>,
    integrity: HashMap<String, String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MapError {
    Syntax(String),
    Type(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ResolvedSpecifier {
    base: String,
    specifier: String,
    takes_prefixes: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ResolvedSpecifiers(HashSet<ResolvedSpecifier>);

pub(crate) struct Warnings<'a>(pub(crate) &'a mut Vec<String>);

impl Warnings<'_> {
    fn add(&mut self, text: String) {
        self.0.push(text);
    }
}

enum Json {
    Map(Vec<(String, Json)>),
    Text(String),
    Other,
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Json, E> {
        Ok(Json::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Json, E> {
        Ok(Json::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Json, E> {
        Ok(Json::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Json, E> {
        Ok(Json::Other)
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Other)
    }

    fn visit_str<E>(self, text: &str) -> Result<Json, E> {
        Ok(Json::Text(text.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Json, A::Error> {
        while items.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Json::Other)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Json, A::Error> {
        let mut map = Vec::new();
        while let Some(entry) = entries.next_entry()? {
            map.push(entry);
        }
        Ok(Json::Map(map))
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

type Entries = Vec<(String, Json)>;

fn take_map(parent: &mut Entries, name: &str) -> Result<Entries, MapError> {
    match parent.iter().rposition(|(key, _)| key == name) {
        None => Ok(Entries::new()),
        Some(index) => match parent.swap_remove(index).1 {
            Json::Map(map) => Ok(map),
            _ => Err(MapError::Type(format!(
                "the \"{name}\" of an import map must be an object"
            ))),
        },
    }
}

fn most_specific_first(a: &str, b: &str) -> Ordering {
    b.encode_utf16().cmp(a.encode_utf16())
}

fn put<T>(sorted: &mut Vec<(String, T)>, key: String, value: T) {
    match sorted.binary_search_by(|(known, _)| most_specific_first(known, &key)) {
        Ok(index) => sorted[index].1 = value,
        Err(index) => sorted.insert(index, (key, value)),
    }
}

fn find<'a, T>(sorted: &'a mut [(String, T)], key: &str) -> Option<&'a mut T> {
    let index = sorted
        .binary_search_by(|(known, _)| most_specific_first(known, key))
        .ok()?;
    Some(&mut sorted[index].1)
}

pub(crate) fn url_like(specifier: &str, base: &Url) -> Option<Url> {
    let relative = ["/", "./", "../"]
        .iter()
        .any(|start| specifier.starts_with(start));
    if relative {
        base.join(specifier).ok()
    } else {
        Url::parse(specifier).ok()
    }
}

fn is_special(url: &Url) -> bool {
    matches!(
        url.scheme(),
        "http" | "https" | "ws" | "wss" | "ftp" | "file"
    )
}

fn applies_to(scope: &str, base: &str) -> bool {
    scope == base || (scope.ends_with('/') && base.starts_with(scope))
}

impl Rules {
    fn parse(entries: Entries, base: &Url, warnings: &mut Warnings<'_>) -> Self {
        let mut rules = Self::default();
        for (key, value) in entries {
            if key.is_empty() {
                warnings.add("an import map can't map an empty specifier".to_owned());
                continue;
            }
            let address = match value {
                Json::Text(value) => url_like(&value, base).ok_or_else(|| {
                    format!("\"{value}\" is not a URL and doesn't start with /, ./ or ../")
                }),
                _ => Err("an address must be a string".to_owned()),
            };
            let address = address.and_then(|address| {
                if key.ends_with('/') && !address.as_str().ends_with('/') {
                    Err(format!("\"{address}\" must end with / as its key does"))
                } else {
                    Ok(address)
                }
            });
            if let Err(reason) = &address {
                warnings.add(format!("import map entry \"{key}\" is ignored: {reason}"));
            }
            let key = url_like(&key, base).map_or(key, String::from);
            put(&mut rules.0, key, address.ok());
        }
        rules
    }

    fn resolve(&self, specifier: &str, takes_prefixes: bool) -> Result<Option<Url>, String> {
        for (key, address) in &self.0 {
            let rest = match specifier.strip_prefix(key.as_str()) {
                Some("") => "",
                Some(rest) if takes_prefixes && key.ends_with('/') => rest,
                _ => continue,
            };
            let Some(address) = address else {
                return Err(format!(
                    "the import map has no usable address for \"{key}\""
                ));
            };
            if rest.is_empty() {
                return Ok(Some(address.clone()));
            }
            return match address.join(rest) {
                Ok(url) if url.as_str().starts_with(address.as_str()) => Ok(Some(url)),
                Ok(_) => Err(format!("it leaves the address of \"{key}\"")),
                Err(_) => Err(format!("it is not a URL below \"{address}\"")),
            };
        }
        Ok(None)
    }

    fn merge_into(self, old: &mut Self, warnings: &mut Warnings<'_>) {
        for (key, address) in self.0 {
            if find(&mut old.0, &key).is_some() {
                warnings.add(format!(
                    "an earlier import map already has a rule for \"{key}\""
                ));
            } else {
                put(&mut old.0, key, address);
            }
        }
    }
}

impl ResolvedSpecifier {
    fn is_covered_by(&self, key: &str) -> bool {
        key == self.specifier
            || (self.takes_prefixes && key.ends_with('/') && self.specifier.starts_with(key))
    }
}

impl ImportMap {
    pub(crate) fn parse(
        text: &str,
        base: &Url,
        warnings: &mut Warnings<'_>,
    ) -> Result<Self, MapError> {
        let json = serde_json::from_str(text)
            .map_err(|error| MapError::Syntax(format!("import map is not valid JSON: {error}")))?;
        let Json::Map(mut top) = json else {
            return Err(MapError::Type("an import map must be an object".to_owned()));
        };
        let imports = take_map(&mut top, "imports")?;
        let imports = Rules::parse(imports, base, warnings);
        let mut scopes = Vec::new();
        for (prefix, rules) in take_map(&mut top, "scopes")? {
            let Json::Map(rules) = rules else {
                return Err(MapError::Type(format!(
                    "the scope \"{prefix}\" of an import map must be an object"
                )));
            };
            match base.join(&prefix) {
                Ok(url) => put(&mut scopes, url.into(), Rules::parse(rules, base, warnings)),
                Err(_) => warnings.add(format!("import map scope \"{prefix}\" is not a URL")),
            }
        }
        let mut integrity = HashMap::new();
        for (key, value) in take_map(&mut top, "integrity")? {
            match (url_like(&key, base), value) {
                (Some(url), Json::Text(value)) => {
                    integrity.insert(url.into(), value);
                },
                (None, _) => warnings.add(format!("import map integrity \"{key}\" is not a URL")),
                (Some(_), _) => warnings.add(format!(
                    "import map integrity of \"{key}\" must be a string"
                )),
            }
        }
        for (key, _) in &top {
            if !["imports", "scopes", "integrity"].contains(&key.as_str()) {
                warnings.add(format!("import map key \"{key}\" is unknown"));
            }
        }
        Ok(Self {
            imports,
            scopes,
            integrity,
        })
    }

    pub(crate) fn merge(
        &mut self,
        mut new: Self,
        resolved: &ResolvedSpecifiers,
        warnings: &mut Warnings<'_>,
    ) {
        let mut keep = |key: &str, used: Option<&ResolvedSpecifier>| {
            if let Some(used) = used {
                warnings.add(format!(
                    "import map rule \"{key}\" comes after \"{}\" was resolved",
                    used.specifier
                ));
            }
            used.is_none()
        };
        for (scope, rules) in &mut new.scopes {
            let used: Vec<_> = resolved
                .0
                .iter()
                .filter(|record| applies_to(scope, &record.base))
                .collect();
            rules.0.retain(|(key, _)| {
                let used = used.iter().find(|record| record.is_covered_by(key));
                keep(key, used.copied())
            });
        }
        new.imports.0.retain(|(key, _)| {
            let used = resolved.0.iter().find(|record| record.is_covered_by(key));
            keep(key, used)
        });
        for (scope, rules) in new.scopes {
            match find(&mut self.scopes, &scope) {
                Some(old) => rules.merge_into(old, warnings),
                None => put(&mut self.scopes, scope, rules),
            }
        }
        for (url, integrity) in new.integrity {
            self.integrity.entry(url).or_insert(integrity);
        }
        new.imports.merge_into(&mut self.imports, warnings);
    }

    pub(crate) fn resolve(
        &self,
        specifier: &str,
        base: &Url,
        resolved: &mut ResolvedSpecifiers,
    ) -> Result<Url, String> {
        let refuse = |reason: String| {
            format!("Failed to resolve module specifier \"{specifier}\": {reason}")
        };
        let as_url = url_like(specifier, base);
        let takes_prefixes = as_url.as_ref().is_none_or(is_special);
        let normalized = as_url.as_ref().map_or(specifier, Url::as_str);
        let mut found = None;
        for (scope, rules) in &self.scopes {
            if applies_to(scope, base.as_str()) {
                found = rules.resolve(normalized, takes_prefixes).map_err(refuse)?;
                if found.is_some() {
                    break;
                }
            }
        }
        if found.is_none() {
            found = self
                .imports
                .resolve(normalized, takes_prefixes)
                .map_err(refuse)?;
        }
        let record = ResolvedSpecifier {
            base: base.as_str().to_owned(),
            specifier: normalized.to_owned(),
            takes_prefixes,
        };
        let url = found.or(as_url).ok_or_else(|| {
            refuse(
                "it is not a URL, doesn't start with /, ./ or ../, and no import map maps it"
                    .into(),
            )
        })?;
        resolved.0.insert(record);
        Ok(url)
    }

    pub(crate) fn integrity(&self, url: &Url) -> &str {
        self.integrity.get(url.as_str()).map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests;
