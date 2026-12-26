//! The declarations of a style, as a page's scripts read and change them.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use livery::PropertyId;
use livery::stylesheet::CssomRule;

use super::*;

/// Which longhands every shorthand stands for, and which shorthands stand for a longhand.
#[derive(Default)]
pub(crate) struct Shorthands {
    parts: HashMap<String, Vec<String>>,
    holders: HashMap<String, Vec<String>>,
}

impl Shorthands {
    pub(crate) fn new(listed: Vec<(String, Vec<String>)>) -> Self {
        let mut holders = HashMap::<String, Vec<String>>::new();
        for (shorthand, parts) in &listed {
            for part in parts {
                holders
                    .entry(part.clone())
                    .or_default()
                    .push(shorthand.clone());
            }
        }
        Self {
            parts: listed.into_iter().collect(),
            holders,
        }
    }

    fn holding(&self, part: &str) -> &[String] {
        self.holders.get(part).map_or(&[], Vec::as_slice)
    }
}

/// The group that a longhand shares with its logical or physical counterparts, and whether it
/// is a logical one.
type Side = (&'static str, bool);

static SIDES: LazyLock<HashMap<&'static str, Side>> = LazyLock::new(|| {
    let all = PropertyId::ALL.iter();
    all.filter_map(|property| {
        let metadata = property.metadata();
        Some((
            metadata.name,
            (metadata.logical_group?, property.is_logical()),
        ))
    })
    .collect()
});

static ALIASES: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| livery::PROPERTY_ALIASES.iter().copied().collect());

/// The properties without an implementation. `all` stands for them too, but gives them no row.
static ONLY_WRITTEN: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    let names = livery::UNIMPLEMENTED_LONGHANDS.iter();
    let names = names.map(|property| property.name);
    names.filter(|name| *name != "unicode-bidi").collect()
});

fn opposed(one: Option<Side>, other: Option<Side>) -> bool {
    one.zip(other)
        .is_some_and(|(one, other)| one.0 == other.0 && one.1 != other.1)
}

/// One longhand. When the value of its shorthand can only be read with the custom properties at
/// hand, `shorthand` names that shorthand and `value` is the text of the whole of it.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Row {
    name: String,
    value: String,
    important: bool,
    shorthand: Option<String>,
}

fn decode(record: &str) -> Vec<Row> {
    let rows = decode_inline_style_rows(record, 4).unwrap_or_default();
    rows.into_iter()
        .filter_map(|row| {
            let [name, value, priority, shorthand] = <[String; 4]>::try_from(row).ok()?;
            Some(Row {
                name,
                value,
                important: !priority.is_empty(),
                shorthand: (!shorthand.is_empty()).then_some(shorthand),
            })
        })
        .collect()
}

fn encode(rows: &[Row]) -> String {
    encode_inline_style_rows(rows.iter().map(|row| {
        vec![
            row.name.clone(),
            row.value.clone(),
            priority(row.important).to_owned(),
            row.shorthand.clone().unwrap_or_default(),
        ]
    }))
}

fn priority(important: bool) -> &'static str {
    if important { "important" } else { "" }
}

fn find(rows: &[Row], name: &str) -> Option<usize> {
    rows.iter().position(|row| row.name == name)
}

/// The rules by which the declarations of one page are read and written.
pub(super) struct Rules {
    handler: Option<Rc<dyn InlineStyleHandler>>,
    shorthands: Rc<Shorthands>,
}

impl Rules {
    pub(super) fn of_call<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Self {
        let host = adoption::host_for_call::<E>(cx);
        let host = host.as_ref().map(|host| host.borrow());
        Self {
            handler: host.as_ref().and_then(|host| host.inline_style.clone()),
            shorthands: host.map_or_else(Rc::default, |host| host.shorthands.clone()),
        }
    }

    fn declared(&self, name: &str, value: &str, important: bool) -> Vec<Row> {
        let row = |name: String, value: String, shorthand: Option<String>| Row {
            name,
            value,
            important,
            shorthand,
        };
        let read = match &self.handler {
            Some(handler) => handler.canonicalize(name, value),
            None => InlineStyleValueResult::PassThrough,
        };
        match read {
            InlineStyleValueResult::PassThrough => vec![row(name.into(), value.into(), None)],
            InlineStyleValueResult::Invalid => Vec::new(),
            InlineStyleValueResult::Canonical(value) => vec![row(name.into(), value, None)],
            InlineStyleValueResult::Expanded(parts) => {
                let listed = self.shorthands.parts.get(name);
                let names = parts.iter().map(|(name, _)| name);
                if !listed.is_some_and(|listed| names.eq(listed)) {
                    return Vec::new();
                }
                let parts = parts.into_iter();
                parts.map(|(name, value)| row(name, value, None)).collect()
            },
            InlineStyleValueResult::SupportedDeferred => {
                let parts = self.shorthands.parts.get(name).into_iter().flatten();
                parts
                    .map(|part| row(part.clone(), value.into(), Some(name.into())))
                    .collect()
            },
        }
    }

    fn parse(&self, text: &str) -> Vec<Row> {
        let mut rows = Vec::<Row>::new();
        for read in livery::cascade::parse_cssom_declarations(text) {
            let name = ALIASES.get(read.name.as_str()).copied();
            let name = name.unwrap_or(&read.name);
            let declared = self.declared(name, &read.value, read.important);
            if name == "all" && !declared.is_empty() {
                rows.retain(|row| {
                    row.important && !read.important || !ONLY_WRITTEN.contains(row.name.as_str())
                });
            }
            for next in declared {
                if let Some(at) = find(&rows, &next.name) {
                    if rows[at].important && !next.important {
                        continue;
                    }
                    rows.remove(at);
                }
                rows.push(next);
            }
        }
        rows
    }

    /// Puts these declarations into the block and says whether that changed it. One that is there
    /// keeps its place, unless a counterpart in the other direction comes after it.
    fn set(rows: &mut Vec<Row>, declared: Vec<Row>) -> bool {
        let side = |row: &Row| SIDES.get(row.name.as_str()).copied();
        let mut sides = rows.iter().map(side).collect::<Vec<_>>();
        let mut changed = false;
        for next in declared {
            let own = side(&next);
            if let Some(at) = find(rows, &next.name) {
                if !sides[at + 1..].iter().any(|later| opposed(own, *later)) {
                    if rows[at] != next {
                        rows[at] = next;
                        changed = true;
                    }
                    continue;
                }
                rows.remove(at);
                sides.remove(at);
            }
            rows.push(next);
            sides.push(own);
            changed = true;
        }
        changed
    }

    fn parts<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        let parts = self.shorthands.parts.get(name);
        let own = parts.is_none().then_some(name);
        parts.into_iter().flatten().map(String::as_str).chain(own)
    }

    fn remove(&self, rows: &mut Vec<Row>, name: &str) -> bool {
        let before = rows.len();
        let mut names = self.parts(name).collect::<HashSet<_>>();
        if name == "all" {
            names.extend(ONLY_WRITTEN.iter());
        }
        rows.retain(|row| row.name != name && !names.contains(row.name.as_str()));
        rows.len() != before
    }

    fn value(&self, rows: &[Row], name: &str) -> String {
        if let Some(at) = find(rows, name) {
            return match rows[at].shorthand {
                Some(_) => String::new(),
                None => rows[at].value.clone(),
            };
        }
        let place = |part: &str| find(rows, part);
        self.shorthand_value(rows, &place, name, false)
            .unwrap_or_default()
    }

    fn important(&self, rows: &[Row], name: &str) -> bool {
        self.parts(name)
            .all(|part| find(rows, part).is_some_and(|at| rows[at].important))
    }

    /// The one text that stands for all of a shorthand's longhands. With `ordered` they also have
    /// to be written together without changing which of them wins.
    fn shorthand_value(
        &self,
        rows: &[Row],
        place: &dyn Fn(&str) -> Option<usize>,
        shorthand: &str,
        ordered: bool,
    ) -> Option<String> {
        let parts = self.shorthands.parts.get(shorthand)?;
        let places = parts.iter().map(|part| place(part));
        let places = places.collect::<Option<Vec<_>>>()?;
        let first = &rows[*places.first()?];
        let mut held = places.iter().map(|at| &rows[*at]);
        if held.any(|row| row.important != first.important) {
            return None;
        }
        if ordered {
            let side = |at: usize| SIDES.get(rows[at].name.as_str()).copied();
            let own = places.iter().filter_map(|at| side(*at));
            let own = own.collect::<HashSet<_>>();
            let strict = first.shorthand.is_none();
            let against = |(group, logical): Side| {
                own.contains(&(group, !logical))
                    || strict && logical && own.contains(&(group, true))
            };
            let mut between = *places.iter().min()?..*places.iter().max()?;
            if !own.is_empty()
                && between.any(|at| !places.contains(&at) && side(at).is_some_and(against))
            {
                return None;
            }
        }
        let mut held = places.iter().map(|at| &rows[*at]);
        let value = if held.any(|row| row.shorthand.is_some()) {
            let mut held = places.iter().map(|at| &rows[*at]);
            held.all(|row| row.shorthand.as_deref() == Some(shorthand) && row.value == first.value)
                .then(|| first.value.clone())
        } else {
            let held = places.iter().map(|at| &rows[*at]);
            let parts = held.map(|row| (row.name.clone(), row.value.clone()));
            let handler = self.handler.as_ref()?;
            handler.reconstruct_shorthand(shorthand, &parts.collect::<Vec<_>>())
        };
        value.filter(|value| !value.is_empty())
    }

    fn text(&self, rows: &[Row]) -> String {
        let places = rows.iter().enumerate();
        let places = places.map(|(at, row)| (row.name.as_str(), at));
        let places = places.collect::<HashMap<_, _>>();
        let mut writer = Writer {
            shorthands: &self.shorthands,
            replaced: self.partly_replaced(rows, &places),
            done: HashSet::new(),
            texts: Vec::new(),
        };
        let place = |part: &str| places.get(part).copied();
        let mut tried = HashSet::new();
        for row in rows {
            if writer.done.contains(row.name.as_str()) {
                continue;
            }
            let earlier = row.shorthand.as_deref();
            if let Some(earlier) = earlier.and_then(|name| writer.replaced.remove_entry(name)) {
                writer.write_earlier(earlier);
                continue;
            }
            let whole = self.shorthands.holding(&row.name).iter();
            let whole = whole.map(|shorthand| (shorthand, &self.shorthands.parts[shorthand]));
            let whole = whole
                .filter(|(shorthand, _)| tried.insert(shorthand.as_str()))
                .filter(|(_, parts)| !parts.iter().any(|part| writer.done.contains(part.as_str())))
                .find_map(|(shorthand, parts)| {
                    let value = self.shorthand_value(rows, &place, shorthand, true)?;
                    Some((shorthand, parts, value))
                });
            match whole {
                Some((shorthand, parts, value)) => {
                    let parts = parts.iter().map(String::as_str).collect::<Vec<_>>();
                    writer.write(&parts, shorthand, &value, row.important);
                },
                None => {
                    let value = row.shorthand.is_none().then_some(row.value.as_str());
                    let value = value.unwrap_or_default();
                    writer.write(&[&row.name], &row.name, value, row.important);
                },
            }
        }
        writer.texts.join(" ")
    }

    /// The text of a rule of a style sheet with its declarations as its `style` has them.
    pub(super) fn rule_text(&self, rule: CssomRule<'_>) -> String {
        match self.handler {
            Some(_) => rule.css_text_with(&|source| self.text(&self.parse(source))),
            None => rule.css_text(),
        }
    }

    /// The shorthands with custom properties that later declarations replaced in part. Written
    /// before those declarations, they still say the same.
    fn partly_replaced<'a>(
        &self,
        rows: &'a [Row],
        places: &HashMap<&'a str, usize>,
    ) -> HashMap<&'a str, Earlier<'a>> {
        let mut found = HashMap::new();
        for row in rows {
            let Some(shorthand) = row.shorthand.as_deref() else {
                continue;
            };
            let Some(parts) = self.shorthands.parts.get(shorthand) else {
                continue;
            };
            if found.contains_key(shorthand) {
                continue;
            }
            let held = parts.iter().map(|part| places.get(part.as_str()));
            let held = held.map(|at| at.map(|at| &rows[*at])).collect::<Vec<_>>();
            let stands =
                |held: &Option<&Row>| held.is_some_and(|other| other.important || !row.important);
            let own = held.iter().flatten();
            let own = own.filter(|other| other.shorthand.as_deref() == Some(shorthand));
            let own = own.map(|other| other.name.as_str()).collect::<Vec<_>>();
            if held.iter().all(stands) && own.len() < held.len() {
                found.insert(shorthand, Earlier { row, own });
            }
        }
        found
    }
}

struct Earlier<'a> {
    row: &'a Row,
    own: Vec<&'a str>,
}

struct Writer<'a> {
    shorthands: &'a Shorthands,
    replaced: HashMap<&'a str, Earlier<'a>>,
    done: HashSet<&'a str>,
    texts: Vec<String>,
}

impl<'a> Writer<'a> {
    fn write_earlier(&mut self, (shorthand, earlier): (&'a str, Earlier<'a>)) {
        let row = earlier.row;
        self.write(&earlier.own, shorthand, &row.value, row.important);
    }

    fn write(&mut self, parts: &[&'a str], name: &str, value: &str, important: bool) {
        for part in parts {
            self.done.insert(part);
            for shorthand in self.shorthands.holding(part) {
                if shorthand == name {
                    continue;
                }
                if let Some(earlier) = self.replaced.remove_entry(shorthand.as_str()) {
                    self.write_earlier(earlier);
                }
            }
        }
        let priority = if important { " !important" } else { "" };
        self.texts.push(format!("{name}: {value}{priority};"));
    }
}

fn arguments<E: ScriptEngine, const N: usize>(
    cx: &mut E::CallCx<'_>,
) -> Result<[String; N], E::Error> {
    let mut read = std::array::from_fn(|_| String::new());
    for (at, text) in read.iter_mut().enumerate() {
        let value = cx.arg(at);
        *text = cx.value_to_string(&value)?;
    }
    Ok(read)
}

struct Parse;
impl<E: ScriptEngine> NativeFn<E> for Parse {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let [text] = arguments::<E, 1>(cx)?;
        let rows = Rules::of_call::<E>(cx).parse(&text);
        cx.make_string(&encode(&rows))
    }
}

struct Text;
impl<E: ScriptEngine> NativeFn<E> for Text {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let [record] = arguments::<E, 1>(cx)?;
        let text = Rules::of_call::<E>(cx).text(&decode(&record));
        cx.make_string(&text)
    }
}

struct Value;
impl<E: ScriptEngine> NativeFn<E> for Value {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let [record, name] = arguments::<E, 2>(cx)?;
        let value = Rules::of_call::<E>(cx).value(&decode(&record), &name);
        cx.make_string(&value)
    }
}

struct Priority;
impl<E: ScriptEngine> NativeFn<E> for Priority {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let [record, name] = arguments::<E, 2>(cx)?;
        let important = Rules::of_call::<E>(cx).important(&decode(&record), &name);
        cx.make_string(priority(important))
    }
}

/// Sets a property, or removes it when the value is empty. Returns nothing when that changes
/// nothing, and otherwise the new text and the new record.
struct Change;
impl<E: ScriptEngine> NativeFn<E> for Change {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let [record, name, value, priority] = arguments::<E, 4>(cx)?;
        let rules = Rules::of_call::<E>(cx);
        let mut rows = decode(&record);
        let changed = if value.is_empty() {
            rules.remove(&mut rows, &name)
        } else {
            let declared = rules.declared(&name, &value, !priority.is_empty());
            let before = rows.len();
            if name == "all" && !declared.is_empty() {
                rows.retain(|row| !ONLY_WRITTEN.contains(row.name.as_str()));
            }
            let fewer = rows.len() < before;
            Rules::set(&mut rows, declared) || fewer
        };
        if !changed {
            return cx.make_string("");
        }
        let text = escape_inline_style_field(&rules.text(&rows));
        cx.make_string(&format!("{text}\n{}", encode(&rows)))
    }
}

pub(super) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Parse>("__styleBlockParse", 1)?;
    engine.set_function::<Text>("__styleBlockText", 1)?;
    engine.set_function::<Value>("__styleBlockValue", 2)?;
    engine.set_function::<Priority>("__styleBlockPriority", 2)?;
    engine.set_function::<Change>("__styleBlockChange", 4)
}
