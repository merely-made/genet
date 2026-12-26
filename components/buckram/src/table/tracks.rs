#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableTrackSpan {
    pub start: f32,
    pub size: f32,
}

impl TableTrackSpan {
    pub fn end(self) -> f32 {
        self.start + self.size
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableTracks {
    tracks: Vec<TableTrackSpan>,
    shown: Vec<bool>,
    spacing: f32,
    end: f32,
    has_shown: bool,
}

impl TableTracks {
    pub(super) fn new(start: f32, spacing: f32) -> Self {
        Self {
            spacing,
            end: start,
            ..Self::default()
        }
    }

    fn next_start(&self) -> f32 {
        self.end + self.spacing
    }

    pub(super) fn push(&mut self, size: f32) {
        let track = TableTrackSpan {
            start: self.next_start(),
            size,
        };
        self.end = track.end();
        self.has_shown = true;
        self.tracks.push(track);
        self.shown.push(true);
    }

    pub(super) fn push_hidden(&mut self) {
        self.tracks.push(TableTrackSpan {
            start: if self.has_shown {
                self.end
            } else {
                self.next_start()
            },
            size: 0.0,
        });
        self.shown.push(false);
    }

    pub(super) fn reserve(&mut self, size: f32) -> TableTrackSpan {
        let reserved = TableTrackSpan {
            start: self.end,
            size,
        };
        self.end = reserved.end();
        reserved
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn track(&self, index: usize) -> TableTrackSpan {
        self.tracks[index]
    }

    pub fn iter(&self) -> impl Iterator<Item = TableTrackSpan> + '_ {
        self.tracks.iter().copied()
    }

    pub fn outer_end(&self) -> f32 {
        if self.has_shown || self.tracks.is_empty() {
            self.next_start()
        } else {
            self.next_start() + self.spacing
        }
    }

    pub fn whole(&self) -> TableTrackSpan {
        self.span(0, self.tracks.len())
    }

    pub fn span(&self, first: usize, count: usize) -> TableTrackSpan {
        let tracks = first..(first + count).min(self.tracks.len());
        let mut shown = tracks.clone().filter(|track| self.shown[*track]);
        let Some(first_shown) = shown.next() else {
            return TableTrackSpan {
                start: self.tracks.get(first).map_or(self.end, |track| track.start),
                size: 0.0,
            };
        };
        let last = shown.next_back().unwrap_or(first_shown);
        let start = self.tracks[first_shown].start;
        TableTrackSpan {
            start,
            size: self.tracks[last].end() - start,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(tracks: &TableTracks, first: usize, count: usize) -> (f32, f32) {
        let span = tracks.span(first, count);
        (span.start, span.size)
    }

    #[test]
    fn hidden_tracks_take_no_room_and_no_spacing() {
        let mut tracks = TableTracks::new(3.0, 2.0);
        tracks.push_hidden();
        tracks.push(10.0);
        tracks.push_hidden();
        tracks.push(30.0);
        assert_eq!(span(&tracks, 0, 1), (5.0, 0.0));
        assert_eq!(span(&tracks, 1, 1), (5.0, 10.0));
        assert_eq!(span(&tracks, 2, 1), (15.0, 0.0));
        assert_eq!(span(&tracks, 3, 1), (17.0, 30.0));
        assert_eq!(span(&tracks, 0, 3), (5.0, 10.0));
        assert_eq!(span(&tracks, 2, 2), (17.0, 30.0));
        assert_eq!(span(&tracks, 0, 4), (5.0, 42.0));
        assert_eq!(tracks.outer_end(), 49.0);
    }

    #[test]
    fn reserved_room_has_no_spacing_of_its_own() {
        let mut tracks = TableTracks::new(0.0, 7.0);
        tracks.push(10.0);
        let reserved = tracks.reserve(20.0);
        tracks.push(5.0);
        assert_eq!((reserved.start, reserved.size), (17.0, 20.0));
        assert_eq!(span(&tracks, 1, 1), (44.0, 5.0));
    }

    #[test]
    fn the_outer_spacing_stays_when_every_track_is_hidden() {
        let mut tracks = TableTracks::new(2.0, 5.0);
        tracks.push_hidden();
        tracks.push_hidden();
        assert_eq!(span(&tracks, 0, 2), (7.0, 0.0));
        assert_eq!(tracks.outer_end(), 12.0);
    }

    #[test]
    fn no_tracks_end_where_they_start() {
        let tracks = TableTracks::new(5.0, 0.0);
        assert_eq!(
            tracks.whole(),
            TableTrackSpan {
                start: 5.0,
                size: 0.0
            }
        );
        assert_eq!(tracks.outer_end(), 5.0);
    }
}
