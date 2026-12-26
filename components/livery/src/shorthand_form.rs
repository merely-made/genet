use std::borrow::Cow;

use crate::cascade::{outline_parts, split_components};
use crate::css_source::split_top_level;
use crate::values::{
    BackgroundParts, BorderStyle, BorderWidth, ComputedColor, SpecifiedColor, TextDecorationLine,
    TextDecorationStyle, TextDecorationThickness,
};
use crate::{PropertyValue, ShorthandId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShorthandForm {
    Sides,
    Line,
    Decoration,
    Container,
}

const INITIAL_LINE: [&str; 3] = ["medium", "none", "currentcolor"];
const INITIAL_CONTAINER_TYPE: &str = "normal";
const INITIAL_DECORATION: [&str; 4] = ["none", "auto", "solid", "currentcolor"];

fn parts(shorthand: ShorthandId, value: &str) -> Option<(Vec<&str>, Vec<usize>)> {
    let metadata = shorthand.metadata();
    let longhands = metadata.longhands.len();
    let written = split_components(value);
    match metadata.form? {
        ShorthandForm::Sides => {
            let given = written.len();
            let places = (0..longhands).map(|side| match (given, side) {
                (1, _) => 0,
                (2, side) => side % 2,
                (3, 3) => 1,
                (_, side) => side,
            });
            (1..=longhands)
                .contains(&given)
                .then(|| (written, places.collect()))
        },
        ShorthandForm::Line => {
            let places = (0..longhands).map(|place| place * 3 / longhands).collect();
            line_parts(&written).map(|line| (line, places))
        },
        ShorthandForm::Decoration => {
            decoration_parts(value, &written).map(|parts| (parts, (0..longhands).collect()))
        },
        ShorthandForm::Container => match split_top_level(value, '/')[..] {
            [names] => Some((vec![names.trim(), INITIAL_CONTAINER_TYPE], vec![0, 1])),
            [names, kind] => Some((vec![names.trim(), kind.trim()], vec![0, 1])),
            _ => None,
        },
    }
}

fn line_parts<'a>(written: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut line = [None; 3];
    for &part in written {
        let place = if line[0].is_none() && part.parse::<BorderWidth>().is_ok() {
            0
        } else if line[1].is_none() && part.parse::<BorderStyle>().is_ok() {
            1
        } else if line[2].is_none() && part.parse::<ComputedColor>().is_ok() {
            2
        } else {
            return None;
        };
        line[place] = Some(part);
    }
    let said = line.iter().zip(INITIAL_LINE);
    (!written.is_empty()).then(|| {
        said.map(|(part, initial)| part.unwrap_or(initial))
            .collect()
    })
}

fn decoration_parts<'a>(value: &'a str, written: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut parts = [None; 4];
    let mut rest = written;
    while let Some((&part, after)) = rest.split_first() {
        let named = |part: &&&str| part.parse::<TextDecorationLine>().is_ok();
        let lines = rest.iter().take_while(named).count();
        let (place, part, after) = if lines > 0 {
            (0, from_to(value, part, rest[lines - 1]), &rest[lines..])
        } else if part.parse::<TextDecorationThickness>().is_ok() {
            (1, part, after)
        } else if part.parse::<TextDecorationStyle>().is_ok() {
            (2, part, after)
        } else if part.parse::<ComputedColor>().is_ok() {
            (3, part, after)
        } else {
            return None;
        };
        if parts[place].replace(part).is_some() {
            return None;
        }
        rest = after;
    }
    let said = parts.iter().zip(INITIAL_DECORATION);
    (!written.is_empty()).then(|| {
        said.map(|(part, initial)| part.unwrap_or(initial))
            .collect()
    })
}

fn from_to<'a>(value: &'a str, first: &str, last: &str) -> &'a str {
    let place = |part: &str| part.as_ptr().addr() - value.as_ptr().addr();
    &value[place(first)..place(last) + last.len()]
}

pub(crate) fn written_parts(shorthand: ShorthandId, value: &str) -> Option<Vec<Cow<'_, str>>> {
    match shorthand {
        ShorthandId::Outline => outline_parts(value).map(|parts| parts.map(Cow::Borrowed).into()),
        ShorthandId::Background => {
            let parts = value.parse::<BackgroundParts<SpecifiedColor>>().ok()?;
            Some(parts.longhand_texts().map(Cow::Owned).into())
        },
        _ => {
            let (written, places) = parts(shorthand, value)?;
            let said = places
                .into_iter()
                .map(|place| Cow::Borrowed(written[place]));
            Some(said.collect())
        },
    }
}

pub(crate) fn typed_parts(shorthand: ShorthandId, value: &str) -> Option<Vec<PropertyValue>> {
    let (written, places) = parts(shorthand, value)?;
    let mut typed = vec![None; written.len()];
    places
        .into_iter()
        .zip(shorthand.metadata().longhands)
        .map(|(place, &longhand)| {
            if typed[place].is_none() {
                typed[place] = PropertyValue::parse(longhand, written[place]).ok();
            }
            typed[place].clone()
        })
        .collect()
}

impl ShorthandForm {
    pub fn specified_text(self, longhands: &[String]) -> Option<String> {
        match self {
            Self::Sides => Some(shortest_sides(longhands)),
            Self::Line => equal_lines(longhands).map(|line| said_apart_from(&INITIAL_LINE, line)),
            Self::Decoration => Some(said_apart_from(
                &INITIAL_DECORATION,
                longhands.iter().map(String::as_str),
            )),
            Self::Container => match longhands {
                [names, kind] if kind == INITIAL_CONTAINER_TYPE => Some(names.clone()),
                [names, kind] => Some(format!("{names} / {kind}")),
                _ => None,
            },
        }
    }

    pub fn computed_text(self, longhands: &[String]) -> Option<String> {
        match self {
            Self::Sides => Some(shortest_sides(longhands)),
            Self::Line => equal_lines(longhands).map(|line| line.join(" ")),
            Self::Decoration | Self::Container => self.specified_text(longhands),
        }
    }
}

fn said_apart_from<'a>(initial: &[&str], values: impl IntoIterator<Item = &'a str>) -> String {
    let said: Vec<_> = values
        .into_iter()
        .zip(initial)
        .filter(|(value, initial)| value != *initial)
        .map(|(value, _)| value)
        .collect();
    if said.is_empty() {
        "none".to_owned()
    } else {
        said.join(" ")
    }
}

fn shortest_sides(sides: &[String]) -> String {
    let given = match sides {
        [_, right, _, left] if left != right => 4,
        [top, _, bottom, _] if bottom != top => 3,
        [first, second, ..] if second != first => 2,
        _ => 1,
    };
    sides[..given].join(" ")
}

fn equal_lines(longhands: &[String]) -> Option<Vec<&str>> {
    longhands
        .chunks(longhands.len().div_ceil(3).max(1))
        .map(|sides| {
            let equal = sides.iter().all(|side| *side == sides[0]);
            equal.then(|| sides[0].as_str())
        })
        .collect()
}
