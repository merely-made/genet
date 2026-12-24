use super::{GridAutoTracks, GridTemplate, RepeatCount, TrackBreadth, TrackListEntry, TrackSize};
use crate::values::{Interpolate, weighted};

impl Interpolate for TrackBreadth {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (Self::Fr(from), Self::Fr(to)) => Some(Self::Fr(weighted(from, to, progress).max(0.0))),
            (Self::LengthPercentage(from), Self::LengthPercentage(to)) => from
                .between(&to, progress)
                .map(|value| Self::LengthPercentage(value.not_negative())),
            _ => None,
        }
    }
}

impl Interpolate for TrackSize {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (Self::Breadth(from), Self::Breadth(to)) => {
                from.between(&to, progress).map(Self::Breadth)
            },
            (Self::MinMax(min, max), Self::MinMax(next_min, next_max)) => Some(Self::MinMax(
                min.interpolate(&next_min, progress),
                max.interpolate(&next_max, progress),
            )),
            (Self::FitContent(from), Self::FitContent(to)) => from
                .between(&to, progress)
                .map(|value| Self::FitContent(value.not_negative())),
            _ => None,
        }
    }
}

type TracksBetweenNames<'a> = Vec<(Option<RepeatCount>, Vec<&'a TrackSize>)>;

fn tracks_between_names(entries: &[TrackListEntry]) -> TracksBetweenNames<'_> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            TrackListEntry::Names(_) => None,
            TrackListEntry::Track(track) => Some((None, vec![track])),
            TrackListEntry::Repeat(count, body) => Some((
                Some(*count),
                tracks_between_names(body)
                    .into_iter()
                    .flat_map(|(_, tracks)| tracks)
                    .collect(),
            )),
        })
        .collect()
}

fn with_tracks(
    entries: &[TrackListEntry],
    tracks: &mut impl Iterator<Item = TrackSize>,
) -> Box<[TrackListEntry]> {
    entries
        .iter()
        .map(|entry| match entry {
            TrackListEntry::Names(_) => entry.clone(),
            TrackListEntry::Track(track) => TrackListEntry::Track(tracks.next().unwrap_or(*track)),
            TrackListEntry::Repeat(count, body) => {
                TrackListEntry::Repeat(*count, with_tracks(body, tracks))
            },
        })
        .collect()
}

fn tracks_between<'a>(
    from: impl Iterator<Item = &'a TrackSize>,
    to: impl Iterator<Item = &'a TrackSize>,
    progress: f64,
) -> (Vec<TrackSize>, bool) {
    let mut moves = false;
    let tracks = from
        .zip(to)
        .map(|(from, to)| {
            let between = from.between(to, progress);
            moves |= between.is_some();
            between.unwrap_or_else(|| from.interpolate(to, progress))
        })
        .collect();
    (tracks, moves)
}

impl Interpolate for GridTemplate {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let (Self::Tracks(from), Self::Tracks(to)) = (self, to) else {
            return None;
        };
        let (from_tracks, to_tracks) = (tracks_between_names(from), tracks_between_names(to));
        let matches = from_tracks.len() == to_tracks.len()
            && from_tracks.iter().zip(&to_tracks).all(|(from, to)| {
                from.0 == to.0
                    && from.1.len() == to.1.len()
                    && !matches!(from.0, Some(RepeatCount::AutoFill | RepeatCount::AutoFit))
            });
        matches.then_some(())?;
        let (tracks, _) = tracks_between(
            from_tracks.iter().flat_map(|(_, tracks)| tracks).copied(),
            to_tracks.iter().flat_map(|(_, tracks)| tracks).copied(),
            progress,
        );
        let names = if progress < 0.5 { from } else { to };
        Some(Self::Tracks(with_tracks(names, &mut tracks.into_iter())))
    }
}

impl Interpolate for GridAutoTracks {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let (tracks, moves) = tracks_between(self.0.iter(), to.0.iter(), progress);
        (moves && self.0.len() == to.0.len()).then(|| Self(tracks.into()))
    }
}
