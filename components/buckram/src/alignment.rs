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
}
