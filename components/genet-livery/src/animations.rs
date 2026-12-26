use std::{collections::HashMap, hash::Hash};

use layout_dom_api::LayoutDom;
use livery::{
    ComputedValues, PropertyId, PropertyValue,
    custom::CustomProperties,
    media::Device,
    values::{AnimationName, AnimationPlayState, Display, TimingFunction},
};

use crate::{
    StylePlane, StyleSet, TextSystem,
    placement::flat_parent_element,
    style::SiblingCounts,
    transitions::{StyleTarget, TARGETS},
};

mod keyframes;
mod timing;

use keyframes::{FrameStyle, Track};
use timing::{Clock, Timing};

#[derive(Clone, Debug)]
struct Animation {
    name: Box<str>,
    timing: Timing,
    clock: Clock,
    tracks: Vec<Track>,
}

impl Animation {
    fn settled(&self, now_ms: f64) -> bool {
        matches!(self.clock, Clock::Held { .. }) || self.clock.time(now_ms) >= self.timing.end_ms()
    }

    fn shows(&self, now_ms: f64) -> bool {
        self.timing.at(self.clock.time(now_ms)).is_some()
    }
}

impl Timing {
    fn of(style: &ComputedValues, index: usize) -> Self {
        Self {
            delay_ms: f64::from(style.animation_delay.cycled(index).milliseconds()),
            duration_ms: f64::from(style.animation_duration.cycled(index).milliseconds()),
            count: style.animation_iteration_count.cycled(index).value(),
            direction: *style.animation_direction.cycled(index),
            fill: *style.animation_fill_mode.cycled(index),
        }
    }
}

fn names_animations(style: &ComputedValues) -> bool {
    let mut names = style.animation_name.items().iter();
    names.any(|name| *name != AnimationName::None)
}

pub(crate) struct AnimatedPage<'a, D> {
    pub dom: &'a D,
    pub style_set: &'a StyleSet,
    pub device: &'a Device,
    pub text: &'a mut TextSystem,
    pub now_ms: f64,
}

impl<D> AnimatedPage<'_, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    fn follow(
        &mut self,
        mut running: Vec<Animation>,
        target: StyleTarget<D::NodeId>,
        style: &ComputedValues,
        styles: &StylePlane<D::NodeId>,
        siblings: &mut SiblingCounts<D::NodeId>,
    ) -> Vec<Animation> {
        let names = style.animation_name.items();
        let mut next = Vec::new();
        for (index, name) in names.iter().enumerate().rev() {
            let Some(name) = name.as_str() else {
                continue;
            };
            let easing = style.animation_timing_function.cycled(index);
            let Some(tracks) = self.tracks(name, easing, target, style, styles, siblings) else {
                continue;
            };
            let timing = Timing::of(style, index);
            let runs = *style.animation_play_state.cycled(index) == AnimationPlayState::Running;
            let held = running
                .iter()
                .rposition(|animation| *animation.name == *name)
                .map(|at| running.remove(at));
            let clock = match held {
                None => Clock::new(self.now_ms, runs),
                Some(held) if held.timing == timing => held.clock.playing(self.now_ms, runs),
                Some(held) => held
                    .clock
                    .held_to(self.now_ms, held.timing.end_ms())
                    .playing(self.now_ms, runs),
            };
            next.push(Animation {
                name: name.into(),
                timing,
                clock,
                tracks,
            });
        }
        next.reverse();
        next
    }

    fn tracks(
        &mut self,
        name: &str,
        easing: &TimingFunction,
        target: StyleTarget<D::NodeId>,
        style: &ComputedValues,
        styles: &StylePlane<D::NodeId>,
        siblings: &mut SiblingCounts<D::NodeId>,
    ) -> Option<Vec<Track>> {
        let (keyframes, source_url) = self.style_set.keyframes(name, self.device)?;
        let (node, pseudo) = target;
        let parent = match pseudo {
            None => flat_parent_element(self.dom, node),
            Some(_) => Some(node),
        };
        let none = CustomProperties::default();
        let frame_style = FrameStyle {
            style,
            parent: parent.and_then(|parent| styles.get(parent)),
            custom: styles.custom_properties(node).unwrap_or(&none),
            source_url,
        };
        let counts = siblings.of(self.dom, node);
        let viewport = self.device.viewport_sizes;
        Some(frame_style.tracks(
            keyframes,
            easing,
            |values| {
                let mut style = style.clone();
                for (property, value) in values {
                    let _ = style.set(property, value);
                }
                styles.recompute(
                    &mut style,
                    target,
                    frame_style.parent,
                    viewport,
                    counts,
                    self.text,
                );
                style
            },
            |style, property| styles.used_color_value(style, property),
        ))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Animations<Id> {
    running: HashMap<StyleTarget<Id>, Vec<Animation>>,
    followed: Option<u64>,
}

impl<Id> Default for Animations<Id> {
    fn default() -> Self {
        Self {
            running: HashMap::new(),
            followed: None,
        }
    }
}

impl<Id: Copy + Eq + Hash> Animations<Id> {
    pub(crate) fn settled(&self, now_ms: f64) -> bool {
        let mut animations = self.running.values().flatten();
        animations.all(|animation| animation.settled(now_ms))
    }

    pub(crate) fn show(&self, now_ms: f64) -> bool {
        let mut animations = self.running.values().flatten();
        animations.any(|animation| animation.shows(now_ms))
    }

    pub(crate) fn animates(
        &self,
        target: StyleTarget<Id>,
        property: PropertyId,
        now_ms: f64,
    ) -> bool {
        self.running.get(&target).is_some_and(|animations| {
            animations.iter().any(|animation| {
                let mut tracks = animation.tracks.iter();
                animation.shows(now_ms) && tracks.any(|track| track.property == property)
            })
        })
    }

    pub(crate) fn update<D: LayoutDom<NodeId = Id>>(
        &mut self,
        mut page: AnimatedPage<'_, D>,
        styles: &StylePlane<Id>,
        restyles: Option<u64>,
    ) {
        if restyles.is_some() && self.followed == restyles {
            return;
        }
        self.followed = restyles;
        let mut previous = std::mem::take(&mut self.running);
        if !styles.styles().any(names_animations) {
            return;
        }
        let mut siblings = SiblingCounts::default();
        let mut pending = vec![page.dom.document()];
        while let Some(node) = pending.pop() {
            let shown = styles.computed_of((node, None));
            if shown.is_some_and(|style| style.display == Display::None) {
                continue;
            }
            for pseudo in TARGETS {
                let target = (node, pseudo);
                let Some(style) = styles.computed_of(target) else {
                    continue;
                };
                if !names_animations(&style) {
                    continue;
                }
                let running = previous.remove(&target).unwrap_or_default();
                let next = page.follow(running, target, &style, styles, &mut siblings);
                if !next.is_empty() {
                    self.running.insert(target, next);
                }
            }
            pending.extend(page.dom.flat_children(node));
        }
    }

    pub(crate) fn apply(&self, styles: &mut StylePlane<Id>, now_ms: f64) {
        for (&target, animations) in &self.running {
            let Some(mut style) = styles.computed_of(target).map(|style| style.into_owned()) else {
                continue;
            };
            let mut values: Vec<(PropertyId, PropertyValue)> = Vec::new();
            for animation in animations {
                let Some(moment) = animation.timing.at(animation.clock.time(now_ms)) else {
                    continue;
                };
                for track in &animation.tracks {
                    let property = track.property;
                    let value = track.value(moment, || styles.used_color_value(&style, property));
                    let _ = style.set(property, value.clone());
                    values.push((property, value));
                }
            }
            if values.is_empty() {
                continue;
            }
            if let Some(style) = styles.style_of_mut(target) {
                for (property, value) in values {
                    let _ = style.set(property, value);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
