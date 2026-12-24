// Copyright 2024 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Properties for specifying font matching attributes.

use core::fmt;

use parlance::{FontStyle, FontWeight, FontWidth};

/// Primary attributes for font matching: [`FontWidth`], [`FontStyle`] and [`FontWeight`].
///
/// These are used to [configure] a [`Query`].
///
/// [configure]: crate::Query::set_attributes
/// [`Query`]: crate::Query
#[derive(Copy, Clone, PartialEq, Default, Debug)]
pub struct Attributes {
    pub width: FontWidth,
    pub style: FontStyle,
    pub weight: FontWeight,
    pub synthesis: AllowedSynthesis,
    pub optical_size: Option<f32>,
}

#[derive(Copy, Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum StyleSynthesis {
    #[default]
    Auto,
    None,
    ObliqueOnly,
}

#[derive(Copy, Clone, Debug, Eq, Hash, PartialEq)]
pub struct AllowedSynthesis {
    pub weight: bool,
    pub style: StyleSynthesis,
}

impl Default for AllowedSynthesis {
    fn default() -> Self {
        Self {
            weight: true,
            style: StyleSynthesis::Auto,
        }
    }
}

impl Attributes {
    /// Creates new attributes from the given width, style and weight.
    pub fn new(width: FontWidth, style: FontStyle, weight: FontWeight) -> Self {
        Self {
            width,
            style,
            weight,
            synthesis: AllowedSynthesis::default(),
            optical_size: None,
        }
    }
}

impl fmt::Display for Attributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "width: {}, style: {}, weight: {}",
            self.width, self.style, self.weight
        )
    }
}
