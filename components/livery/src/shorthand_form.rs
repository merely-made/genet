use crate::cascade::{outline_parts, split_components};
use crate::values::{BorderStyle, BorderWidth, ComputedColor};
use crate::{PropertyValue, ShorthandId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShorthandForm {
    Sides,
    Line,
}

const INITIAL_LINE: [&str; 3] = ["medium", "none", "currentcolor"];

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

pub(crate) fn written_parts(shorthand: ShorthandId, value: &str) -> Option<Vec<&str>> {
    if shorthand == ShorthandId::Outline {
        return outline_parts(value).map(Vec::from);
    }
    let (written, places) = parts(shorthand, value)?;
    Some(places.into_iter().map(|place| written[place]).collect())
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
            Self::Line => {
                let line = equal_lines(longhands)?;
                let said: Vec<_> = line
                    .into_iter()
                    .zip(INITIAL_LINE)
                    .filter(|(value, initial)| value != initial)
                    .map(|(value, _)| value)
                    .collect();
                Some(if said.is_empty() {
                    "none".to_owned()
                } else {
                    said.join(" ")
                })
            },
        }
    }

    pub fn computed_text(self, longhands: &[String]) -> Option<String> {
        match self {
            Self::Sides => Some(shortest_sides(longhands)),
            Self::Line => equal_lines(longhands).map(|line| line.join(" ")),
        }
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
