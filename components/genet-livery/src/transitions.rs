use std::{collections::HashMap, hash::Hash};

use buckram::PseudoElement;
use layout_dom_api::LayoutDom;
use livery::{
    AnimationClass, ComputedValues, PropertyId, PropertyValue,
    values::{Display, TimingFunction, TransitionBehavior},
};

use crate::StylePlane;

pub(crate) type StyleTarget<Id> = (Id, Option<PseudoElement>);

pub(crate) const TARGETS: [Option<PseudoElement>; 5] = [
    None,
    Some(PseudoElement::Before),
    Some(PseudoElement::After),
    Some(PseudoElement::Marker),
    Some(PseudoElement::Backdrop),
];

#[derive(Clone, Debug)]
struct Transition {
    property: PropertyId,
    from: PropertyValue,
    to: PropertyValue,
    start_ms: f64,
    duration_ms: f64,
    timing: TimingFunction,
    reverses_to: PropertyValue,
    shortening: f64,
    automatic: bool,
}

impl Transition {
    fn ended(&self, now_ms: f64) -> bool {
        now_ms >= self.start_ms + self.duration_ms
    }

    fn eased(&self, now_ms: f64) -> f64 {
        if self.ended(now_ms) {
            1.0
        } else if now_ms < self.start_ms {
            0.0
        } else {
            self.timing
                .sample((now_ms - self.start_ms) / self.duration_ms)
        }
    }

    fn value(&self, now_ms: f64) -> PropertyValue {
        if self.ended(now_ms) {
            self.to.clone()
        } else if now_ms < self.start_ms {
            self.from.clone()
        } else {
            self.from.interpolate(&self.to, self.eased(now_ms))
        }
    }
}

struct Matching {
    duration_ms: f64,
    delay_ms: f64,
    timing: TimingFunction,
    behavior: TransitionBehavior,
}

impl Matching {
    fn find(style: &ComputedValues, property: PropertyId) -> Option<Self> {
        let index =
            style
                .transition_property
                .position(property, style.writing_mode, style.direction)?;
        Some(Self {
            duration_ms: f64::from(style.transition_duration.cycled(index).milliseconds()),
            delay_ms: f64::from(style.transition_delay.cycled(index).milliseconds()),
            timing: style.transition_timing_function.cycled(index).clone(),
            behavior: *style.transition_behavior.cycled(index),
        })
    }

    fn joins(&self, from: &PropertyValue, to: &PropertyValue) -> bool {
        self.duration_ms + self.delay_ms > 0.0
            && (self.behavior == TransitionBehavior::AllowDiscrete || from.interpolates_with(to))
    }

    fn start(
        &self,
        property: PropertyId,
        from: PropertyValue,
        to: PropertyValue,
        now_ms: f64,
    ) -> Transition {
        Transition {
            property,
            reverses_to: from.clone(),
            from,
            to,
            start_ms: now_ms + self.delay_ms,
            duration_ms: self.duration_ms,
            timing: self.timing.clone(),
            shortening: 1.0,
            automatic: true,
        }
    }

    fn reverse(&self, running: Transition, from: PropertyValue, now_ms: f64) -> Transition {
        let ahead = running.shortening * (1.0 - running.eased(now_ms));
        let shortening = (1.0 - ahead).abs().min(1.0);
        Transition {
            property: running.property,
            from,
            to: running.reverses_to,
            start_ms: now_ms + self.delay_ms.max(0.0) + self.delay_ms.min(0.0) * shortening,
            duration_ms: self.duration_ms * shortening,
            timing: self.timing.clone(),
            reverses_to: running.to,
            shortening,
            automatic: true,
        }
    }
}

struct StyleChange<'a, Id> {
    before: Option<(&'a StylePlane<Id>, &'a ComputedValues)>,
    after: (&'a StylePlane<Id>, &'a ComputedValues),
    now_ms: f64,
}

impl<Id: Copy + Eq + Hash> StyleChange<'_, Id> {
    fn transitions(
        &self,
        mut running: Vec<Transition>,
        animated: impl Fn(PropertyId) -> bool,
    ) -> Option<Vec<Transition>> {
        let style = self.after.1;
        let follow = |property, running: &mut Vec<Transition>| {
            let own = running
                .iter()
                .position(|transition| transition.property == property)
                .map(|index| running.swap_remove(index));
            self.follow(property, own, &animated)
        };
        let display = follow(PropertyId::Display, &mut running);
        if style.display == Display::None && display.is_none() {
            return None;
        }
        let mut next = Vec::from_iter(display);
        let changes =
            may_transition(style) && self.before.is_some_and(|(_, before)| before != style);
        if changes || !running.is_empty() {
            for &property in PropertyId::ALL {
                if property != PropertyId::Display
                    && !property.is_logical()
                    && property.metadata().animation != AnimationClass::None
                {
                    next.extend(follow(property, &mut running));
                }
            }
        }
        Some(next)
    }

    fn follow(
        &self,
        property: PropertyId,
        running: Option<Transition>,
        animated: &impl Fn(PropertyId) -> bool,
    ) -> Option<Transition> {
        let from = match running {
            Some(running) if !running.automatic => return Some(running),
            Some(running) if !running.ended(self.now_ms) => return self.redirect(running),
            Some(ended) => ended.to,
            None => {
                let (plane, before) = self.before?;
                if before.has_same(self.after.1, property) || animated(property) {
                    return None;
                }
                plane.used_color_value(before, property)
            },
        };
        let to = self.target(property);
        let matching = Matching::find(self.after.1, property)?;
        (from != to && matching.joins(&from, &to))
            .then(|| matching.start(property, from, to, self.now_ms))
    }

    fn redirect(&self, running: Transition) -> Option<Transition> {
        let property = running.property;
        let matching = Matching::find(self.after.1, property)?;
        let to = self.target(property);
        if running.to == to {
            return Some(running);
        }
        let from = running.value(self.now_ms);
        if from == to || !matching.joins(&from, &to) {
            None
        } else if running.reverses_to == to {
            Some(matching.reverse(running, from, self.now_ms))
        } else {
            Some(matching.start(property, from, to, self.now_ms))
        }
    }

    fn target(&self, property: PropertyId) -> PropertyValue {
        let (plane, style) = self.after;
        plane.used_color_value(style, property)
    }
}

fn may_transition(style: &ComputedValues) -> bool {
    let durations = style.transition_duration.items().iter();
    let delays = style.transition_delay.items().iter();
    durations
        .map(|time| time.milliseconds())
        .any(|time| time > 0.0)
        || delays
            .map(|time| time.milliseconds())
            .any(|time| time > 0.0)
}

#[derive(Clone, Debug)]
pub(crate) struct Transitions<Id> {
    running: HashMap<StyleTarget<Id>, Vec<Transition>>,
}

impl<Id> Default for Transitions<Id> {
    fn default() -> Self {
        Self {
            running: HashMap::new(),
        }
    }
}

impl<Id: Copy + Eq + Hash> Transitions<Id> {
    pub(crate) fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    pub(crate) fn settled(&self, now_ms: f64) -> bool {
        self.running
            .values()
            .flatten()
            .all(|transition| transition.ended(now_ms))
    }

    pub(crate) fn play(
        &mut self,
        node: Id,
        property: PropertyId,
        [from, to]: [PropertyValue; 2],
        start_ms: f64,
        duration_ms: f64,
    ) {
        let own = self.running.entry((node, None)).or_default();
        own.retain(|transition| transition.property != property);
        own.push(Transition {
            property,
            reverses_to: from.clone(),
            from,
            to,
            start_ms,
            duration_ms,
            timing: TimingFunction::Linear,
            shortening: 1.0,
            automatic: false,
        });
    }

    pub(crate) fn update<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        before: &StylePlane<Id>,
        after: &StylePlane<Id>,
        now_ms: f64,
        animated: impl Fn(StyleTarget<Id>, PropertyId) -> bool,
    ) {
        if self.running.is_empty() && !after.styles().any(may_transition) {
            return;
        }
        let mut previous = std::mem::take(&mut self.running);
        let mut pending = vec![(dom.document(), true)];
        while let Some((node, mut was_rendered)) = pending.pop() {
            let mut is_rendered = true;
            for pseudo in TARGETS {
                let target = (node, pseudo);
                let Some(style) = after.computed_of(target) else {
                    continue;
                };
                let old = before
                    .computed_of(target)
                    .filter(|old| was_rendered && old.display != Display::None);
                let next = StyleChange {
                    before: old.as_deref().map(|old| (before, old)),
                    after: (after, &*style),
                    now_ms,
                }
                .transitions(previous.remove(&target).unwrap_or_default(), |property| {
                    animated(target, property)
                });
                if pseudo.is_none() {
                    was_rendered = old.is_some();
                    is_rendered = next.is_some();
                }
                if !is_rendered {
                    break;
                }
                if let Some(next) = next.filter(|next| !next.is_empty()) {
                    self.running.insert(target, next);
                }
            }
            if is_rendered {
                pending.extend(dom.flat_children(node).map(|child| (child, was_rendered)));
            }
        }
    }

    pub(crate) fn apply(&self, styles: &mut StylePlane<Id>, now_ms: f64) {
        for (&target, transitions) in &self.running {
            if let Some(style) = styles.style_of_mut(target) {
                for transition in transitions {
                    let _ = style.set(transition.property, transition.value(now_ms));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
