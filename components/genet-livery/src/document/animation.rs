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
        let opacity =
            |value: f32| PropertyValue::Opacity(Opacity::from_value(value.clamp(0.0, 1.0)));
        self.transitions.play(
            node,
            PropertyId::Opacity,
            [opacity(from), opacity(to)],
            start_ms,
            duration_ms,
        );
        if let Some(layout) = self.layout.as_mut() {
            layout.sampled = false;
        }
        self.cached = None;
        true
    }

    pub fn pump(&mut self, now_ms: f64) -> bool {
        if !now_ms.is_finite() || now_ms <= self.clock_ms {
            return false;
        }
        let moves = !self.settled();
        self.clock_ms = now_ms;
        if moves {
            self.mark_layout_dirty();
        }
        moves
    }

    pub fn settled(&self) -> bool {
        let transitions_settled = self.transitions.settled(self.clock_ms);
        let keyframe_settled = self.keyframe_animation.as_ref().is_none_or(|animation| {
            animation.paused || self.clock_ms >= animation.start_ms + animation.duration_ms
        });
        transitions_settled && keyframe_settled
    }

    pub(in crate::document) fn animate(&self, styles: &mut StylePlane<D::NodeId>) {
        styles.take_overflow_back();
        self.transitions.apply(styles, self.clock_ms);
        self.apply_keyframe_animation(styles);
        styles.give_overflow_to_viewport(&self.dom);
    }

    fn apply_keyframe_animation(&self, styles: &mut StylePlane<D::NodeId>) {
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
            ((sample_at_ms - animation.start_ms) / animation.duration_ms).clamp(0.0, 1.0)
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
                    timing: frame_timing(frame).unwrap_or_else(|| animation.timing.clone()),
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
                    &animation.timing,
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
                    style.animation_timing_function.clone(),
                    style.animation_play_state == AnimationPlayState::Paused,
                ));
            }
        }
        self.dom
            .dom_children(id)
            .find_map(|child| self.find_keyframe_animation(child, styles))
    }

    pub(in crate::document) fn schedule_transitions(&mut self, styles: &StylePlane<D::NodeId>) {
        let Some(layout) = self.layout.as_ref().or(self.identity_source.as_ref()) else {
            return;
        };
        let animated = self.keyframe_animation.as_ref().and_then(|animation| {
            let (keyframes, _) = self.style_set.keyframes(&animation.name, &self.device)?;
            Some((animation.node, keyframe_properties(keyframes)))
        });
        self.transitions.update(
            &self.dom,
            &layout.styles,
            styles,
            self.clock_ms,
            |(node, pseudo), property| {
                pseudo.is_none()
                    && animated.as_ref().is_some_and(|(animated, properties)| {
                        *animated == node && properties.contains(&property)
                    })
            },
        );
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
    offset: f64,
    timing: TimingFunction,
    properties: Vec<PropertyId>,
    style: ComputedValues,
}

fn keyframe_value(
    frames: &[ComputedFrame],
    property: PropertyId,
    progress: f64,
    timing: &TimingFunction,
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
                &frame.timing,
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
            let span = (*right_offset - *left_offset).max(f64::EPSILON);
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
        DeclaredValue::Value(PropertyValue::TimingFunction(timing)) => Some(timing.computed()),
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
        PropertyValue::AutoColor(color) => PropertyValue::AutoColor(
            color.map(|color| livery::values::ComputedColor::Absolute(color.resolve_used(context))),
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
