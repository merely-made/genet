use std::collections::BTreeMap;

use super::pending::resolve_pending;
use super::{
    ColorComputeContext, DeclaredValue, MatchedCustomDeclaration, MatchedDeclaration, Priority,
};
use crate::custom::{CustomDeclaredValue, CustomProperties, resolve_custom_map};
use crate::values::{BackgroundImage, ComputedColor, Overflow, SystemColor, UsedColorContext};
use crate::{ComputedValues, PropertyId, PropertySet, PropertyValue};

pub fn cascade_reporting_inheritance(
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    declarations: &[MatchedDeclaration],
    custom_declarations: &[MatchedCustomDeclaration],
    color_context: ColorComputeContext,
    resolve_image_url: impl Fn(&str, Option<&str>) -> String,
) -> (ComputedValues, CustomProperties, PropertySet) {
    let custom = custom_properties(parent_custom, custom_declarations);
    let mut winners = Winners::new(declarations);
    let mut style = Style {
        computed: parent.map(ComputedValues::for_child).unwrap_or_default(),
        taken: parent.map(|_| PropertySet::inherited()).unwrap_or_default(),
        parent,
        custom: &custom,
        resolve_image_url,
    };
    for property in [PropertyId::WritingMode, PropertyId::Direction] {
        if winners.declared.contains(property) {
            style.apply(property, winners.of(property));
        }
    }
    let (writing_mode, direction) = (style.computed.writing_mode, style.computed.direction);
    for property in winners.declared.iter() {
        let physical = property.to_physical(writing_mode, direction);
        if physical != property {
            winners.offer(physical, winners.positions[property as usize]);
        }
    }
    for property in winners.declared.iter() {
        style.apply(property, winners.of(property));
    }
    let Style {
        mut computed,
        taken,
        ..
    } = style;
    compute_colors(&mut computed, parent, color_context);
    [computed.overflow_x, computed.overflow_y] =
        Overflow::computed_pair([computed.overflow_x, computed.overflow_y]);
    computed.compute_alignment(parent);
    (computed, custom, taken)
}

fn custom_properties(
    parent: Option<&CustomProperties>,
    declarations: &[MatchedCustomDeclaration],
) -> CustomProperties {
    let mut winners: BTreeMap<&str, (Priority, &CustomDeclaredValue)> = BTreeMap::new();
    for matched in declarations {
        let priority = Priority::from_parts(
            matched.declaration.important,
            matched.origin,
            matched.layer,
            matched.specificity,
            matched.source_order,
        );
        let offered = (priority, &matched.declaration.value);
        let held = winners.entry(&matched.declaration.name).or_insert(offered);
        if priority >= held.0 {
            *held = offered;
        }
    }
    let winners = winners.into_iter().map(|(name, (_, value))| (name, value));
    resolve_custom_map(parent, winners)
}

struct Winners<'a> {
    declarations: &'a [MatchedDeclaration],
    positions: [usize; PropertyId::ALL.len()],
    declared: PropertySet,
}

impl<'a> Winners<'a> {
    fn new(declarations: &'a [MatchedDeclaration]) -> Self {
        let mut winners = Self {
            declarations,
            positions: [0; PropertyId::ALL.len()],
            declared: PropertySet::default(),
        };
        for (position, matched) in declarations.iter().enumerate() {
            winners.offer(matched.declaration.property, position);
        }
        winners
    }

    fn offer(&mut self, property: PropertyId, position: usize) {
        let rank = |position: usize| (Priority::new(&self.declarations[position]), position);
        let held = self.positions[property as usize];
        if !self.declared.contains(property) || rank(position) > rank(held) {
            self.declared.insert(property);
            self.positions[property as usize] = position;
        }
    }

    fn of(&self, property: PropertyId) -> &'a MatchedDeclaration {
        &self.declarations[self.positions[property as usize]]
    }
}

struct Style<'a, F> {
    computed: ComputedValues,
    taken: PropertySet,
    parent: Option<&'a ComputedValues>,
    custom: &'a CustomProperties,
    resolve_image_url: F,
}

impl<F: Fn(&str, Option<&str>) -> String> Style<'_, F> {
    fn apply(&mut self, target: PropertyId, matched: &MatchedDeclaration) {
        let initial = ComputedValues::initial();
        let resolved;
        let value = match &matched.declaration.value {
            DeclaredValue::Pending(pending) => {
                resolved = resolve_pending(pending, matched.declaration.property, self.custom);
                &resolved
            },
            value => value,
        };
        let source = match value {
            DeclaredValue::Value(value) => {
                self.taken.remove(target);
                let value = self.with_image_urls(value.clone(), matched.source_url.as_deref());
                self.computed
                    .set(target, value)
                    .unwrap_or_else(|_| panic!("generated value type mismatch for {target:?}"));
                return;
            },
            DeclaredValue::Initial => {
                self.taken.remove(target);
                initial
            },
            DeclaredValue::Inherit => {
                if self.parent.is_some() {
                    self.taken.insert(target);
                }
                self.parent.unwrap_or(initial)
            },
            DeclaredValue::Unset if target.metadata().inherited => self.parent.unwrap_or(initial),
            DeclaredValue::Unset => initial,
            DeclaredValue::Pending(_) => unreachable!("pending values resolve above"),
        };
        self.computed.copy_property_from(target, source);
    }

    fn with_image_urls(&self, mut value: PropertyValue, source: Option<&str>) -> PropertyValue {
        match &mut value {
            PropertyValue::BackgroundImage(BackgroundImage::Url(url)) => {
                *url = (self.resolve_image_url)(url, source).into_boxed_str();
            },
            PropertyValue::Content(content) => {
                content.map_image_urls(|url| (self.resolve_image_url)(url, source));
            },
            _ => {},
        }
        value
    }
}

fn compute_colors(
    computed: &mut ComputedValues,
    parent: Option<&ComputedValues>,
    context: ColorComputeContext,
) {
    let scheme = computed
        .color_scheme
        .used_scheme(context.preferred_scheme, context.normal_scheme);
    let used = |foreground| UsedColorContext::with_palette(foreground, context.palette, scheme);
    let initial = context.palette.get(scheme, SystemColor::CanvasText);
    let inherited = parent.map_or(initial, |parent| parent.color.resolve_used(used(initial)));
    let used = used(inherited);
    computed.color = ComputedColor::Absolute(computed.color.resolve_used(used));
    computed.resolve_system_colors_in_place(used);
}
