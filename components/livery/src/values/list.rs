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

    pub fn fit(&mut self, count: usize)
    where
        T: Clone,
    {
        if self.items().len() != count {
            let fitted = (0..count).map(|index| self.cycled(index).clone()).collect();
            *self = Self::of(fitted).unwrap_or_else(|| self.clone());
        }
    }

    pub(crate) fn change(&mut self, change: impl FnMut(&mut T))
    where
        T: Clone,
    {
        match &mut self.0 {
            Items::One(item) => std::slice::from_mut(item),
            Items::Many(items) => Arc::make_mut(items),
        }
        .iter_mut()
        .for_each(change);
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

const LONGEST_REPEATED_LIST: usize = 1024;

fn common_multiple(first: usize, second: usize) -> usize {
    let (mut divisor, mut rest) = (first, second);
    while rest > 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    first / divisor * second
}

impl<T: Interpolate> Interpolate for CommaList<T> {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let count = common_multiple(self.items().len(), to.items().len());
        (T::REPEATS_IN_LISTS && count <= LONGEST_REPEATED_LIST).then_some(())?;
        (0..count)
            .map(|index| self.cycled(index).between(to.cycled(index), progress))
            .collect::<Option<_>>()
            .and_then(Self::of)
    }
}
