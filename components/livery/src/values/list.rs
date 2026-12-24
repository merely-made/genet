use std::sync::Arc;

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct CommaList<T>(Items<T>);

#[derive(Clone, Debug, PartialEq)]
enum Items<T> {
    One(T),
    Many(Arc<[T]>),
}

impl<T> CommaList<T> {
    pub const fn one(item: T) -> Self {
        Self(Items::One(item))
    }

    pub fn items(&self) -> &[T] {
        match &self.0 {
            Items::One(item) => std::slice::from_ref(item),
            Items::Many(items) => items,
        }
    }

    pub fn cycled(&self, index: usize) -> &T {
        let items = self.items();
        &items[index % items.len()]
    }

    pub(crate) fn of(mut items: Vec<T>) -> Option<Self> {
        match items.len() {
            0 => None,
            1 => items.pop().map(Self::one),
            _ => Some(Self(Items::Many(items.into()))),
        }
    }
}

impl<T: FromStr<Err = ParseError>> FromStr for CommaList<T> {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let items = crate::css_source::split_top_level(input, ',')
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        Self::of(items).ok_or(ParseError::expected("a comma-separated list"))
    }
}

impl<T: fmt::Display> fmt::Display for CommaList<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, item) in self.items().iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            item.fmt(formatter)?;
        }
        Ok(())
    }
}

impl<T: ResolveViewport> ResolveViewport for CommaList<T> {
    const RESOLVES_RELATIVE: bool = T::RESOLVES_RELATIVE;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self(match &self.0 {
            Items::One(item) => Items::One(item.resolve_relative_lengths(environment)),
            Items::Many(items) => Items::Many(
                items
                    .iter()
                    .map(|item| item.resolve_relative_lengths(environment))
                    .collect(),
            ),
        })
    }
}

impl<T: Clone> Interpolate for CommaList<T> {}
