use std::cmp::Ordering;

use livery::cascade::{DeclaredValue, keyframe_value};
use livery::custom::CustomProperties;
use livery::stylesheet::{Keyframe, Keyframes};
use livery::values::TimingFunction;
use livery::{AnimationClass, ComputedValues, PropertyId, PropertyValue};

use super::timing::Moment;

#[derive(Clone, Debug)]
struct Key {
    offset: f64,
    value: Option<PropertyValue>,
    easing: TimingFunction,
}

#[derive(Clone, Debug)]
pub(super) struct Track {
    pub property: PropertyId,
    keys: Vec<Key>,
}

pub(super) struct FrameStyle<'a> {
    pub style: &'a ComputedValues,
    pub parent: Option<&'a ComputedValues>,
    pub custom: &'a CustomProperties,
    pub source_url: Option<&'a str>,
}

impl FrameStyle<'_> {
    pub(super) fn tracks(
        &self,
        keyframes: &Keyframes,
        easing: &TimingFunction,
        mut compute: impl FnMut(Vec<(PropertyId, PropertyValue)>) -> ComputedValues,
        used: impl Fn(&ComputedValues, PropertyId) -> PropertyValue,
    ) -> Vec<Track> {
        let mut frames: Vec<_> = keyframes.frames().iter().collect();
        frames.sort_by(|one, other| {
            let order = one.offset().partial_cmp(&other.offset());
            order.unwrap_or(Ordering::Equal)
        });
        let mut tracks = Vec::new();
        for frame in frames {
            let values = self.values(frame);
            let properties: Vec<_> = values.iter().map(|(property, _)| *property).collect();
            let style = compute(values);
            let easing = own_easing(frame).unwrap_or_else(|| easing.clone());
            for property in properties {
                let key = Key {
                    offset: frame.offset(),
                    value: Some(used(&style, property)),
                    easing: easing.clone(),
                };
                put(&mut tracks, property, key);
            }
        }
        for track in &mut tracks {
            track.close(easing);
        }
        tracks
    }

    fn values(&self, frame: &Keyframe) -> Vec<(PropertyId, PropertyValue)> {
        let mut values: Vec<(PropertyId, PropertyValue)> = Vec::new();
        for declaration in &frame.declarations().declarations {
            if declaration.property.metadata().animation == AnimationClass::None {
                continue;
            }
            let (property, value) = keyframe_value(
                declaration.property,
                &declaration.value,
                self.style,
                self.parent,
                self.custom,
            );
            values.retain(|(held, _)| *held != property);
            values.push((property, with_image_urls(value, self.source_url)));
        }
        values
    }
}

fn put(tracks: &mut Vec<Track>, property: PropertyId, key: Key) {
    let at = tracks.iter().position(|track| track.property == property);
    let at = at.unwrap_or_else(|| {
        tracks.push(Track {
            property,
            keys: Vec::new(),
        });
        tracks.len() - 1
    });
    let keys = &mut tracks[at].keys;
    if keys.last().is_some_and(|last| last.offset == key.offset) {
        keys.pop();
    }
    keys.push(key);
}

fn own_easing(frame: &Keyframe) -> Option<TimingFunction> {
    let declarations = frame.declarations().declarations.iter().rev();
    let mut easings = declarations
        .filter(|declaration| declaration.property == PropertyId::AnimationTimingFunction);
    match &easings.next()?.value {
        DeclaredValue::Value(PropertyValue::TimingFunctionList(list)) => {
            Some(list.cycled(0).computed())
        },
        _ => None,
    }
}

impl Track {
    fn close(&mut self, easing: &TimingFunction) {
        let own = |offset| Key {
            offset,
            value: None,
            easing: easing.clone(),
        };
        if self.keys.first().is_none_or(|key| key.offset > 0.0) {
            self.keys.insert(0, own(0.0));
        }
        if self.keys.last().is_none_or(|key| key.offset < 1.0) {
            self.keys.push(own(1.0));
        }
    }

    pub(super) fn value(&self, moment: Moment, own: impl Fn() -> PropertyValue) -> PropertyValue {
        let starts = &self.keys[..self.keys.len() - 1];
        let start = starts
            .iter()
            .rposition(|key| key.offset <= moment.progress)
            .unwrap_or(0);
        let [start, end] = [&self.keys[start], &self.keys[start + 1]];
        let share = (moment.progress - start.offset) / (end.offset - start.offset);
        let eased = start.easing.sample_in(share, moment.before);
        let value = |key: &Key| key.value.clone().unwrap_or_else(&own);
        if eased == 0.0 {
            value(start)
        } else if eased == 1.0 {
            value(end)
        } else {
            value(start).interpolate(&value(end), eased)
        }
    }
}

fn with_image_urls(value: PropertyValue, source_url: Option<&str>) -> PropertyValue {
    match value {
        PropertyValue::ImageList(mut images) => {
            images.map_urls(&|url| genet_document_resources::resolve_url(source_url, url));
            PropertyValue::ImageList(images)
        },
        value => value,
    }
}
