#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScrollPlace {
    Start,
    Center,
    End,
    #[default]
    Nearest,
}

impl ScrollPlace {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "start" => Self::Start,
            "center" => Self::Center,
            "end" => Self::End,
            "nearest" => Self::Nearest,
            _ => return None,
        })
    }

    pub fn flipped(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
            Self::Center | Self::Nearest => self,
        }
    }

    pub fn shift(self, start: f32, extent: f32, room: f32) -> f32 {
        let end = start + extent - room;
        match self {
            Self::Start => start,
            Self::Center => (start + end) / 2.0,
            Self::End => end,
            Self::Nearest if start < 0.0 && end <= 0.0 => start.max(end),
            Self::Nearest if start >= 0.0 && end > 0.0 => end.min(start),
            Self::Nearest => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ScrollPlace::{Center, End, Nearest, Start};

    #[test]
    fn a_box_moves_to_its_place() {
        let shifts =
            |start, extent| [Start, Center, End, Nearest].map(|p| p.shift(start, extent, 100.0));
        assert_eq!(shifts(150.0, 20.0), [150.0, 110.0, 70.0, 70.0]);
        assert_eq!(shifts(-30.0, 20.0), [-30.0, -70.0, -110.0, -30.0]);
        assert_eq!(shifts(10.0, 20.0)[3], 0.0);
        assert_eq!(shifts(-10.0, 200.0)[3], 0.0);
        assert_eq!(shifts(10.0, 200.0)[3], 10.0);
    }
}
