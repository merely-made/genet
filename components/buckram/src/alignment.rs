#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OverflowAlignment {
    #[default]
    Default,
    Safe,
    Unsafe,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SelfPosition {
    #[default]
    Auto,
    Normal,
    Start,
    End,
    Center,
    Stretch,
    Baseline,
    LastBaseline,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SelfAlignment {
    pub position: SelfPosition,
    pub overflow: OverflowAlignment,
}

impl SelfAlignment {
    pub const fn of(position: SelfPosition) -> Self {
        Self {
            position,
            overflow: OverflowAlignment::Default,
        }
    }

    pub fn is_safe(self) -> bool {
        self.overflow == OverflowAlignment::Safe
    }

    pub fn fits_content(self) -> bool {
        !matches!(
            self.position,
            SelfPosition::Auto | SelfPosition::Normal | SelfPosition::Stretch
        )
    }

    pub(crate) fn space_before(self, free: f32) -> f32 {
        let free = if self.is_safe() { free.max(0.0) } else { free };
        match self.position {
            SelfPosition::Center => free / 2.0,
            SelfPosition::End => free,
            SelfPosition::LastBaseline => free.max(0.0),
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ContentPosition {
    #[default]
    Normal,
    Start,
    End,
    Center,
    Stretch,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ContentAlignment {
    pub position: ContentPosition,
    pub overflow: OverflowAlignment,
}

impl ContentAlignment {
    pub const fn of(position: ContentPosition) -> Self {
        Self {
            position,
            overflow: OverflowAlignment::Default,
        }
    }

    pub fn is_safe(self) -> bool {
        self.overflow == OverflowAlignment::Safe
    }

    pub(crate) fn space_before_blocks(self, free: f32) -> f32 {
        let is_unsafe = self.overflow == OverflowAlignment::Unsafe;
        let free = if is_unsafe { free } else { free.max(0.0) };
        match self.position {
            ContentPosition::Center => free / 2.0,
            ContentPosition::SpaceAround | ContentPosition::SpaceEvenly => free.max(0.0) / 2.0,
            ContentPosition::End => free,
            _ => 0.0,
        }
    }
}
