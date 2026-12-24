use livery::ComputedValues;

use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn animate_opacity(
        &mut self,
        node: D::NodeId,
        from: f32,
        to: f32,
        start_ms: f64,
        duration_ms: f64,
    ) -> bool {
        if !from.is_finite()
            || !to.is_finite()
            || !start_ms.is_finite()
            || !duration_ms.is_finite()
            || duration_ms < 0.0
        {
            return false;
        }
        self.clock_ms = start_ms;
        self.transitions
            .retain(|transition| transition.property != PropertyId::Opacity);
        self.transitions.push(PropertyTransition {
            node,
            property: PropertyId::Opacity,
            from: PropertyValue::Opacity(Opacity::from_value(from.clamp(0.0, 1.0))),
            to: PropertyValue::Opacity(Opacity::from_value(to.clamp(0.0, 1.0))),
            start_ms,
            duration_ms,
            automatic: false,
        });
        self.cached = None;
        true
    }

    pub fn pump(&mut self, now_ms: f64) -> bool {
        if (self.transitions.is_empty() && self.keyframe_animation.is_none()) || !now_ms.is_finite()
        {
            return false;
        }
        let next = now_ms.max(self.clock_ms);
        let changed = next != self.clock_ms;
        self.clock_ms = next;
        if changed {
            self.cached = None;
            self.layout_dirty = true;
        }
        changed
    }

    pub fn settled(&self) -> bool {
        let transitions_settled = self
            .transitions
            .iter()
            .all(|transition| self.clock_ms >= transition.start_ms + transition.duration_ms);
        let keyframe_settled = self.keyframe_animation.as_ref().is_none_or(|animation| {
            animation.paused || self.clock_ms >= animation.start_ms + animation.duration_ms
        });
        transitions_settled && keyframe_settled
    }

    pub(in crate::document) fn apply_transitions(&self, styles: &mut StylePlane<D::NodeId>) {
        for transition in &self.transitions {
            let progress = if transition.duration_ms == 0.0 {
                1.0
            } else {
                ((self.clock_ms - transition.start_ms) / transition.duration_ms).clamp(0.0, 1.0)
                    as f32
            };
            let value = transition.from.interpolate(&transition.to, progress);
            if let Some(style) = styles.get_mut(transition.node) {
                let _ = style.set(transition.property, value);
            }
        }
    }

    pub(in crate::document) fn apply_keyframe_animation(&self, styles: &mut StylePlane<D::NodeId>) {
        let Some(animation) = self.keyframe_animation.as_ref() else {
            return;
        };
        let Some((keyframes, source_url)) =
            self.style_set.keyframes(&animation.name, &self.device)
        else {
            return;
        };
        let sample_at_ms = if animation.paused {
            animation.scheduled_at_ms
        } else {
            self.clock_ms
        };
        let progress = if animation.duration_ms == 0.0 {
            1.0
        } else {
            ((sample_at_ms - animation.start_ms) / animation.duration_ms).clamp(0.0, 1.0) as f32
        };
        if sample_at_ms < animation.start_ms {
            return;
        }
        let Some(base) = styles.get(animation.node).cloned() else {
            return;
        };
        let Some(context) = styles.used_color_context(animation.node) else {
            return;
        };
        let frames = keyframes
            .frames()
            .iter()
            .filter_map(|frame| {
                let values = frame_values(frame);
                let properties = values.iter().map(|(property, _)| *property).collect();
                let viewport = self.device.viewport_sizes;
                let style =
                    styles.recomputed_with(&self.dom, animation.node, viewport, values)?;
                Some(ComputedFrame {
                    offset: frame.offset(),
                    timing: frame_timing(frame).unwrap_or(animation.timing),
                    properties,
                    style,
                })
            })
            .collect::<Vec<_>>();
        let updates = keyframe_properties(keyframes)
            .into_iter()
            .filter_map(|property| {
                keyframe_value(
                    &frames,
                    property,
                    progress,
                    animation.timing,
                    base.get(property),
                    context,
                    source_url,
                )
                .map(|value| (property, value))
            })
            .collect::<Vec<_>>();
        if let Some(style) = styles.get_mut(animation.node) {
            for (property, value) in updates {
                let _ = style.set(property, value);
            }
        }
    }

    pub(in crate::document) fn schedule_keyframe_animation(
        &mut self,
        styles: &StylePlane<D::NodeId>,
    ) {
        let candidate = self.find_keyframe_animation(self.dom.document(), styles);
        let Some((node, name, duration_ms, delay_ms, timing, paused)) = candidate else {
            self.keyframe_animation = None;
            return;
        };
        if self.keyframe_animation.as_ref().is_some_and(|animation| {
            animation.node == node
                && animation.name.as_ref() == name.as_str()
                && animation.duration_ms == duration_ms
                && animation.delay_ms == delay_ms
                && animation.timing == timing
                && animation.paused == paused
        }) {
            return;
        }
        self.keyframe_animation = Some(KeyframeAnimation {
            node,
            name: name.into_boxed_str(),
            start_ms: self.clock_ms + delay_ms,
            duration_ms,
            delay_ms,
            timing,
            paused,
            scheduled_at_ms: self.clock_ms,
        });
    }

    pub(in crate::document) fn find_keyframe_animation(
        &self,
        id: D::NodeId,
        styles: &StylePlane<D::NodeId>,
    ) -> Option<(D::NodeId, String, f64, f64, TimingFunction, bool)> {
        if let Some(style) = styles.get(id)
            && let AnimationName::Name(name) = &style.animation_name
        {
            let duration_ms = f64::from(style.animation_duration.milliseconds());
            if duration_ms > 0.0 && self.style_set.keyframes(name, &self.device).is_some() {
                return Some((
                    id,
                    name.to_string(),
                    duration_ms,
                    f64::from(style.animation_delay.milliseconds()),
                    style.animation_timing_function,
                    style.animation_play_state == AnimationPlayState::Paused,
                ));
            }
        }
        self.dom
            .dom_children(id)
            .find_map(|child| self.find_keyframe_animation(child, styles))
    }

    pub(in crate::document) fn finish_completed_transitions(&mut self) {
        let clock_ms = self.clock_ms;
        let mut finished = Vec::new();
        self.transitions.retain(|transition| {
            let done =
                transition.automatic && clock_ms >= transition.start_ms + transition.duration_ms;
            if done {
                finished.push(transition.clone());
            }
            !done
        });
        if let Some(layout) = self.layout.as_mut() {
            for transition in finished {
                if let Some(style) = layout.styles.get_mut(transition.node) {
                    let _ = style.set(transition.property, transition.to);
                }
            }
        }
    }

    pub(in crate::document) fn schedule_transitions(&mut self, styles: &StylePlane<D::NodeId>) {
        let Some(layout) = self.layout.as_ref().or(self.identity_source.as_ref()) else {
            return;
        };
        let mut scheduled = Vec::new();
        for &property in TransitionProperty::TRANSITIONABLE {
            if self
                .transitions
                .iter()
                .any(|transition| transition.property == property)
            {
                continue;
            }
            if let Some(transition) =
                self.find_property_transition(self.dom.document(), &layout.styles, styles, property)
            {
                scheduled.push(transition);
            }
        }
        self.transitions.extend(scheduled);
    }

    pub(in crate::document) fn find_property_transition(
        &self,
        id: D::NodeId,
        previous: &StylePlane<D::NodeId>,
        styles: &StylePlane<D::NodeId>,
        property: PropertyId,
    ) -> Option<PropertyTransition<D::NodeId>> {
        if let (Some(old), Some(new)) = (previous.get(id), styles.get(id)) {
            let duration_ms = f64::from(new.transition_duration.milliseconds());
            if duration_ms > 0.0 && new.transition_property.includes_property(property) {
                let from = previous.resolve_used_color_value(id, old.get(property));
                let to = styles.resolve_used_color_value(id, new.get(property));
                if from != to {
                    return Some(PropertyTransition {
                        node: id,
                        property,
                        from,
                        to,
                        start_ms: self.clock_ms,
                        duration_ms,
                        automatic: true,
                    });
                }
            }
        }
        self.dom
            .dom_children(id)
            .find_map(|child| self.find_property_transition(child, previous, styles, property))
    }
}

fn keyframe_properties(keyframes: &Keyframes) -> Vec<PropertyId> {
    let mut properties = Vec::new();
    for declaration in keyframes
        .frames()
        .iter()
        .flat_map(|frame| &frame.declarations().declarations)
    {
        if declaration.property.metadata().animation != AnimationClass::None
            && matches!(declaration.value, DeclaredValue::Value(_))
            && !properties.contains(&declaration.property)
        {
            properties.push(declaration.property);
        }
    }
    properties
}

struct ComputedFrame {
    offset: f32,
    timing: TimingFunction,
    properties: Vec<PropertyId>,
    style: ComputedValues,
}

fn keyframe_value(
    frames: &[ComputedFrame],
    property: PropertyId,
    progress: f32,
    timing: TimingFunction,
    fallback: PropertyValue,
    context: livery::values::UsedColorContext,
    source_url: Option<&str>,
) -> Option<PropertyValue> {
    let samples = frames
        .iter()
        .filter(|frame| frame.properties.contains(&property))
        .map(|frame| {
            let value = frame.style.get(property);
            (
                frame.offset,
                resolve_keyframe_color_value(value, context, source_url),
                frame.timing,
            )
        })
        .collect::<Vec<_>>();
    let first_offset = samples.first().map(|(offset, _, _)| *offset)?;
    let mut samples = samples;
    if first_offset > 0.0 {
        samples.insert(
            0,
            (
                0.0,
                resolve_keyframe_color_value(fallback.clone(), context, None),
                timing,
            ),
        );
    }
    if samples.last().is_some_and(|(offset, _, _)| *offset < 1.0) {
        samples.push((
            1.0,
            resolve_keyframe_color_value(fallback, context, None),
            timing,
        ));
    }
    for pair in samples.windows(2) {
        let [(left_offset, left_value, timing), (right_offset, right_value, _)] = pair else {
            continue;
        };
        if progress < *right_offset {
            let span = (*right_offset - *left_offset).max(f32::EPSILON);
            let local = ((progress - *left_offset) / span).clamp(0.0, 1.0);
            return Some(left_value.interpolate(right_value, timing.sample(local)));
        }
    }
    samples.last().map(|(_, value, _)| value.clone())
}

fn frame_values(frame: &Keyframe) -> Vec<(PropertyId, PropertyValue)> {
    let mut values = Vec::new();
    for declaration in &frame.declarations().declarations {
        values.retain(|(property, _)| *property != declaration.property);
        if let DeclaredValue::Value(value) = &declaration.value {
            values.push((declaration.property, value.clone()));
        }
    }
    values
}

fn frame_value(frame: &Keyframe, property: PropertyId) -> Option<&DeclaredValue> {
    frame
        .declarations()
        .declarations
        .iter()
        .rev()
        .find(|declaration| declaration.property == property)
        .map(|declaration| &declaration.value)
}

fn frame_timing(frame: &Keyframe) -> Option<TimingFunction> {
    match frame_value(frame, PropertyId::AnimationTimingFunction)? {
        DeclaredValue::Value(PropertyValue::TimingFunction(timing)) => Some(*timing),
        _ => None,
    }
}

fn resolve_keyframe_color_value(
    value: PropertyValue,
    context: livery::values::UsedColorContext,
    source_url: Option<&str>,
) -> PropertyValue {
    match value {
        PropertyValue::Color(color) => PropertyValue::Color(
            livery::values::ComputedColor::Absolute(color.resolve_used(context)),
        ),
        PropertyValue::BackgroundImage(livery::values::BackgroundImage::LinearGradient {
            from,
            to,
        }) => PropertyValue::BackgroundImage(livery::values::BackgroundImage::LinearGradient {
            from: livery::values::ComputedColor::Absolute(from.resolve_used(context)),
            to: livery::values::ComputedColor::Absolute(to.resolve_used(context)),
        }),
        PropertyValue::BackgroundImage(livery::values::BackgroundImage::Url(url)) => {
            PropertyValue::BackgroundImage(livery::values::BackgroundImage::Url(
                genet_document_resources::resolve_url(source_url, &url).into_boxed_str(),
            ))
        },
        PropertyValue::BoxShadow(livery::values::BoxShadow::Value(mut shadow)) => {
            shadow.color =
                livery::values::ComputedColor::Absolute(shadow.color.resolve_used(context));
            PropertyValue::BoxShadow(livery::values::BoxShadow::Value(shadow))
        },
        value => value,
    }
}
