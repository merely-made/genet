use std::cell::Cell;

use crate::media::{ViewportSize, ViewportSizes};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContainerAxisSize {
    Deferred,
    Fallback,
    Size(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TreeCounts {
    Deferred,
    Counts { index: u32, count: u32 },
}

impl TreeCounts {
    pub const fn new(index: u32, count: u32) -> Self {
        Self::Counts { index, count }
    }

    pub(super) const fn index(self) -> Option<f32> {
        match self {
            Self::Deferred => None,
            Self::Counts { index, .. } => Some(index as f32),
        }
    }

    pub(super) const fn count(self) -> Option<f32> {
        match self {
            Self::Deferred => None,
            Self::Counts { count, .. } => Some(count as f32),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FontLength {
    Size,
    LineHeight,
    ZeroAdvance,
    CapHeight,
    XHeight,
    IdeographAdvance,
}

impl FontLength {
    pub const ALL: [Self; 6] = [
        Self::Size,
        Self::LineHeight,
        Self::ZeroAdvance,
        Self::CapHeight,
        Self::XHeight,
        Self::IdeographAdvance,
    ];

    pub(super) const fn share_of_size(self) -> f32 {
        match self {
            Self::Size | Self::IdeographAdvance => 1.0,
            Self::LineHeight => 1.2,
            Self::CapHeight => 0.7,
            Self::ZeroAdvance | Self::XHeight => 0.5,
        }
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontLengths([Option<f32>; FontLength::ALL.len()]);

impl FontLengths {
    pub const UNKNOWN: Self = Self([None; FontLength::ALL.len()]);
    pub const INITIAL_SIZE: f32 = 16.0;

    pub const fn of_size(size: f32) -> Self {
        Self::UNKNOWN.with(FontLength::Size, size)
    }

    pub const fn with(mut self, length: FontLength, px: f32) -> Self {
        self.0[length as usize] = Some(px);
        self
    }

    pub const fn get(self, length: FontLength) -> Option<f32> {
        self.0[length as usize]
    }

    pub fn assumed(mut self) -> Self {
        let size = self.get(FontLength::Size).unwrap_or(Self::INITIAL_SIZE);
        for length in FontLength::ALL {
            self.0[length as usize].get_or_insert(size * length.share_of_size());
        }
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FontOwner {
    Element,
    Root,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MissingLengths {
    font: u8,
    root_font: u8,
    containers: bool,
}

impl MissingLengths {
    const NONE: Self = Self {
        font: 0,
        root_font: 0,
        containers: false,
    };
    const CONTAINERS: Self = Self {
        containers: true,
        ..Self::NONE
    };

    const fn of_font(owner: FontOwner, length: FontLength) -> Self {
        match owner {
            FontOwner::Element => Self {
                font: length.bit(),
                ..Self::NONE
            },
            FontOwner::Root => Self {
                root_font: length.bit(),
                ..Self::NONE
            },
        }
    }

    pub fn font(self) -> impl Iterator<Item = FontLength> {
        named(self.font)
    }

    pub fn root_font(self) -> impl Iterator<Item = FontLength> {
        named(self.root_font)
    }

    pub const fn fonts(self) -> bool {
        self.font | self.root_font != 0
    }

    pub const fn containers(self) -> bool {
        self.containers
    }

    pub const fn any(self) -> bool {
        self.fonts() || self.containers
    }

    pub const fn union(self, other: Self) -> Self {
        Self {
            font: self.font | other.font,
            root_font: self.root_font | other.root_font,
            containers: self.containers || other.containers,
        }
    }
}

fn named(lengths: u8) -> impl Iterator<Item = FontLength> {
    FontLength::ALL
        .into_iter()
        .filter(move |length| lengths & length.bit() != 0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelativeLengthEnvironment<'a> {
    pub viewport: ViewportSizes,
    pub container_width: ContainerAxisSize,
    pub container_height: ContainerAxisSize,
    pub vertical_writing: bool,
    pub tree_counts: TreeCounts,
    pub font: FontLengths,
    pub root_font: FontLengths,
    missing: Option<&'a Cell<MissingLengths>>,
}

impl<'a> RelativeLengthEnvironment<'a> {
    const fn with_both_axes(viewport: ViewportSizes, size: ContainerAxisSize) -> Self {
        Self {
            viewport,
            container_width: size,
            container_height: size,
            vertical_writing: false,
            tree_counts: TreeCounts::Deferred,
            font: FontLengths::UNKNOWN,
            root_font: FontLengths::UNKNOWN,
            missing: None,
        }
    }

    pub const fn viewport(viewport: ViewportSizes) -> Self {
        Self::with_both_axes(viewport, ContainerAxisSize::Deferred)
    }

    pub const fn container_fallback(viewport: ViewportSizes) -> Self {
        Self::with_both_axes(viewport, ContainerAxisSize::Fallback)
    }

    pub fn containers(viewport: ViewportSizes, width: Option<f32>, height: Option<f32>) -> Self {
        let axis =
            |size: Option<f32>| size.map_or(ContainerAxisSize::Fallback, ContainerAxisSize::Size);
        Self {
            container_width: axis(width),
            container_height: axis(height),
            ..Self::viewport(viewport)
        }
    }

    pub const fn with_container_axes(
        mut self,
        width: ContainerAxisSize,
        height: ContainerAxisSize,
    ) -> Self {
        self.container_width = width;
        self.container_height = height;
        self
    }

    pub fn with_container_fallback(mut self) -> Self {
        for axis in [&mut self.container_width, &mut self.container_height] {
            if *axis == ContainerAxisSize::Deferred {
                *axis = ContainerAxisSize::Fallback;
            }
        }
        self
    }

    pub const fn uniform_viewport(width: f32, height: f32) -> Self {
        Self::viewport(ViewportSizes::uniform(width, height))
    }

    pub const fn with_vertical_writing(mut self, vertical_writing: bool) -> Self {
        self.vertical_writing = vertical_writing;
        self
    }

    pub const fn with_tree_counts(mut self, tree_counts: TreeCounts) -> Self {
        self.tree_counts = tree_counts;
        self
    }

    pub const fn with_font(mut self, font: FontLengths) -> Self {
        self.font = font;
        self
    }

    pub const fn with_root_font(mut self, root_font: FontLengths) -> Self {
        self.root_font = root_font;
        self
    }

    pub const fn noting(mut self, missing: &'a Cell<MissingLengths>) -> Self {
        self.missing = Some(missing);
        self
    }

    fn note(self, missing: MissingLengths) {
        if let Some(noted) = self.missing {
            noted.set(noted.get().union(missing));
        }
    }

    pub(super) fn font_length(self, owner: FontOwner, length: FontLength) -> Option<f32> {
        let known = match owner {
            FontOwner::Element => self.font.get(length),
            FontOwner::Root => self.root_font.get(length),
        };
        if known.is_none() {
            self.note(MissingLengths::of_font(owner, length));
        }
        known
    }

    pub(super) fn inline_of(self, viewport: ViewportSize) -> f32 {
        if self.vertical_writing {
            viewport.height
        } else {
            viewport.width
        }
    }

    pub(super) fn block_of(self, viewport: ViewportSize) -> f32 {
        if self.vertical_writing {
            viewport.width
        } else {
            viewport.height
        }
    }

    pub(super) fn of_container(self, vertical: bool) -> Option<f32> {
        let (axis, fallback) = if vertical {
            (self.container_height, self.viewport.small.height)
        } else {
            (self.container_width, self.viewport.small.width)
        };
        match axis {
            ContainerAxisSize::Deferred => {
                self.note(MissingLengths::CONTAINERS);
                None
            },
            ContainerAxisSize::Fallback => Some(fallback),
            ContainerAxisSize::Size(value) => Some(value),
        }
    }
}
