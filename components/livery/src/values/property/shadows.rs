use std::sync::Arc;

use cssparser::Parser;

use super::*;
use crate::values::read::component;
use crate::values::{
    Interpolate, LengthUnit, RelativeLengthEnvironment, ResolveViewport, SpecifiedColor,
};

/// One shadow. What the author left out stays left out until the value is computed.
#[derive(Clone, Debug, PartialEq)]
pub struct Shadow<C = ComputedColor> {
    pub inset: bool,
    pub offset_x: LengthPercentage,
    pub offset_y: LengthPercentage,
    pub blur_radius: Option<LengthPercentage>,
    pub spread_radius: Option<LengthPercentage>,
    pub color: Option<C>,
}

/// The shadows of a box or of its text, the topmost first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shadows<const OF_BOX: bool>(Option<Arc<[Shadow]>>);

pub type BoxShadow = Shadows<true>;
pub type TextShadow = Shadows<false>;

const NOTHING: LengthPercentage = LengthPercentage::Length(Length::ZERO);

impl Shadow {
    pub fn blur(&self) -> LengthPercentage {
        self.blur_radius.unwrap_or(NOTHING)
    }

    pub fn spread(&self) -> LengthPercentage {
        self.spread_radius.unwrap_or(NOTHING)
    }

    pub fn color(&self) -> &ComputedColor {
        self.color.as_ref().unwrap_or(&ComputedColor::CURRENT_COLOR)
    }

    fn unseen(&self) -> Self {
        Self {
            inset: self.inset,
            offset_x: NOTHING,
            offset_y: NOTHING,
            blur_radius: self.blur_radius.map(|_| NOTHING),
            spread_radius: self.spread_radius.map(|_| NOTHING),
            color: Some(ComputedColor::Absolute(Color::TRANSPARENT)),
        }
    }

    fn is_computed(&self) -> bool {
        let is_px = |length: &LengthPercentage| matches!(length, LengthPercentage::Length(length) if length.unit == LengthUnit::Px);
        let settled = |length: &Option<LengthPercentage>| length.as_ref().is_some_and(is_px);
        is_px(&self.offset_x)
            && is_px(&self.offset_y)
            && settled(&self.blur_radius)
            && self.spread_radius.as_ref().is_none_or(is_px)
            && self.color.is_some()
    }
}

/// The shadows as a script reads them back: a color keeps the name that the author gave it.
pub(crate) fn specified_shadows(input: &str, of_box: bool) -> Option<String> {
    if input.trim().eq_ignore_ascii_case("none") {
        return Some("none".to_owned());
    }
    let written = |shadow| {
        let shadow = Shadow::<SpecifiedColor>::read(shadow, of_box).ok()?;
        Some(shadow.to_string())
    };
    let shadows = crate::css_source::split_top_level(input, ',')
        .into_iter()
        .map(written)
        .collect::<Option<Vec<_>>>()?;
    Some(shadows.join(", "))
}

impl<C: FromStr> Shadow<C> {
    fn read(input: &str, of_box: bool) -> Result<Self, ParseError> {
        let mut inset = false;
        let mut color = None;
        let mut lengths = Vec::new();
        let mut after_length = false;
        let mut parser = Parser::new(input);
        while let Some(word) = component(&mut parser) {
            if of_box && !inset && word.eq_ignore_ascii_case("inset") {
                inset = true;
                after_length = false;
            } else if color.is_none()
                && let Ok(read) = word.parse()
            {
                color = Some(read);
                after_length = false;
            } else if lengths.is_empty() || after_length {
                lengths.push(match word.parse()? {
                    LengthPercentage::Zero => NOTHING,
                    length if length.has_percentage() => {
                        return Err(ParseError::expected("a shadow length"));
                    },
                    length => length,
                });
                after_length = true;
            } else {
                return Err(ParseError::expected("shadow lengths that stand together"));
            }
        }
        let most = if of_box { 4 } else { 3 };
        if !(2..=most).contains(&lengths.len()) {
            return Err(ParseError::expected("the lengths of a shadow"));
        }
        let blur_radius = lengths.get(2).copied();
        if blur_radius.is_some_and(LengthPercentage::is_negative) {
            return Err(ParseError::expected("a blur that is not negative"));
        }
        Ok(Self {
            inset,
            offset_x: lengths[0],
            offset_y: lengths[1],
            blur_radius,
            spread_radius: lengths.get(3).copied(),
            color,
        })
    }
}

impl Interpolate for Shadow {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        (self.inset == to.inset).then_some(())?;
        let spread_radius = match (self.spread_radius, to.spread_radius) {
            (None, None) => None,
            _ => Some(self.spread().between(&to.spread(), progress)?),
        };
        Some(Self {
            inset: self.inset,
            offset_x: self.offset_x.between(&to.offset_x, progress)?,
            offset_y: self.offset_y.between(&to.offset_y, progress)?,
            blur_radius: Some(self.blur().between(&to.blur(), progress)?.not_negative()),
            spread_radius,
            color: Some(self.color().between(to.color(), progress)?),
        })
    }
}

impl<C: fmt::Display> fmt::Display for Shadow<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(color) = &self.color {
            write!(formatter, "{color} ")?;
        }
        write!(formatter, "{} {}", self.offset_x, self.offset_y)?;
        for length in [self.blur_radius, self.spread_radius].into_iter().flatten() {
            write!(formatter, " {length}")?;
        }
        if self.inset {
            formatter.write_str(" inset")?;
        }
        Ok(())
    }
}

impl<const OF_BOX: bool> Shadows<OF_BOX> {
    pub const NONE: Self = Self(None);

    pub fn items(&self) -> &[Shadow] {
        self.0.as_deref().unwrap_or_default()
    }

    pub fn change_colors(&mut self, change: &mut impl FnMut(&mut ComputedColor)) {
        for index in 0..self.items().len() {
            let old = self.items()[index].color();
            let mut color = old.clone();
            change(&mut color);
            if color != *old
                && let Some(shadows) = &mut self.0
            {
                Arc::make_mut(shadows)[index].color = Some(color);
            }
        }
    }
}

impl<const OF_BOX: bool> Interpolate for Shadows<OF_BOX> {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let (from, to) = (self.items(), to.items());
        let mixed = (0..from.len().max(to.len()))
            .map(|index| match (from.get(index), to.get(index)) {
                (Some(from), Some(to)) => from.between(to, progress),
                (Some(from), None) => from.between(&from.unseen(), progress),
                (None, Some(to)) => to.unseen().between(to, progress),
                (None, None) => None,
            })
            .collect::<Option<Arc<[_]>>>()?;
        (!mixed.is_empty()).then_some(Self(Some(mixed)))
    }
}

impl<const OF_BOX: bool> ResolveViewport for Shadows<OF_BOX> {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        if self.items().iter().all(Shadow::is_computed) {
            return self.clone();
        }
        let computed = |length: LengthPercentage| length.resolve_relative(environment);
        let shadows = self.items().iter().map(|shadow| Shadow {
            inset: shadow.inset,
            offset_x: computed(shadow.offset_x),
            offset_y: computed(shadow.offset_y),
            blur_radius: Some(computed(shadow.blur()).not_negative()),
            spread_radius: OF_BOX.then(|| computed(shadow.spread())),
            color: Some(shadow.color().clone()),
        });
        Self(Some(shadows.collect()))
    }
}

impl<const OF_BOX: bool> FromStr for Shadows<OF_BOX> {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("none") {
            return Ok(Self::NONE);
        }
        crate::css_source::split_top_level(input, ',')
            .into_iter()
            .map(|shadow| Shadow::read(shadow, OF_BOX))
            .collect::<Result<_, _>>()
            .map(|shadows| Self(Some(shadows)))
    }
}

impl<const OF_BOX: bool> fmt::Display for Shadows<OF_BOX> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shadows = self.items().iter();
        let Some(first) = shadows.next() else {
            return formatter.write_str("none");
        };
        write!(formatter, "{first}")?;
        shadows.try_for_each(|shadow| write!(formatter, ", {shadow}"))
    }
}
