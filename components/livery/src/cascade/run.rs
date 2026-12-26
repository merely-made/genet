use std::cell::OnceCell;
use std::collections::BTreeMap;

use super::pending::resolve_pending;
use super::{
    ColorComputeContext, DeclaredValue, MatchedCustomDeclaration, MatchedDeclaration, Priority,
    RolledBack,
};
use crate::custom::{CustomDeclaredValue, CustomProperties, resolve_custom_map};
use crate::values::{
    ComputedColor, Direction, Overflow, SystemColor, UsedColorContext, WritingMode,
};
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
            style.apply(property, &winners);
        }
    }
    winners.offer_logical(style.computed.writing_mode, style.computed.direction);
    for property in winners.declared.iter() {
        style.apply(property, &winners);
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
        let priority = Priority::of_custom(matched);
        let offered = (priority, &matched.declaration.value);
        let held = winners.entry(&matched.declaration.name).or_insert(offered);
        if priority >= held.0 {
            *held = offered;
        }
    }
    let winners = winners.into_iter().map(|(name, (_, value))| (name, value));
    let first = |name: &str, gone: &RolledBack| {
        let candidates = declarations
            .iter()
            .filter(|matched| matched.declaration.name == name)
            .map(|matched| (Priority::of_custom(matched), &matched.declaration.value));
        gone.first_left(candidates)
    };
    let mut gone: BTreeMap<&str, RolledBack> = BTreeMap::new();
    resolve_custom_map(parent, winners, &mut |name, how| {
        let gone = gone.entry(name).or_default();
        let (current, _) = first(name, gone)?;
        gone.take_out(&current, how);
        first(name, gone).map(|(_, value)| value)
    })
}

struct Winners<'a> {
    declarations: &'a [MatchedDeclaration],
    positions: [usize; PropertyId::ALL.len()],
    declared: PropertySet,
    writing_mode: WritingMode,
    direction: Direction,
    /// The position of every declaration beside its physical property, for `revert`.
    sorted: OnceCell<Vec<(PropertyId, usize)>>,
}

impl<'a> Winners<'a> {
    fn new(declarations: &'a [MatchedDeclaration]) -> Self {
        let mut winners = Self {
            declarations,
            positions: [0; PropertyId::ALL.len()],
            declared: PropertySet::default(),
            writing_mode: WritingMode::HorizontalTb,
            direction: Direction::Ltr,
            sorted: OnceCell::new(),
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

    fn offer_logical(&mut self, writing_mode: WritingMode, direction: Direction) {
        (self.writing_mode, self.direction) = (writing_mode, direction);
        self.sorted = OnceCell::new();
        for property in self.declared.iter() {
            let physical = self.physical(property);
            if physical != property {
                self.offer(physical, self.positions[property as usize]);
            }
        }
    }

    fn physical(&self, property: PropertyId) -> PropertyId {
        property.to_physical(self.writing_mode, self.direction)
    }

    fn of(&self, property: PropertyId) -> &'a MatchedDeclaration {
        &self.declarations[self.positions[property as usize]]
    }

    /// The winner among what is left for a property and its logical forms.
    fn behind(&self, property: PropertyId, gone: &RolledBack) -> Option<&'a MatchedDeclaration> {
        let property = self.physical(property);
        let sorted = self.sorted.get_or_init(|| {
            let declared = self.declarations.iter().zip(0..);
            let mut sorted: Vec<_> = declared
                .map(|(matched, position)| (self.physical(matched.declaration.property), position))
                .collect();
            sorted.sort_unstable();
            sorted
        });
        let first = sorted.partition_point(|(other, _)| *other < property);
        let candidates = sorted[first..]
            .iter()
            .take_while(|(other, _)| *other == property)
            .map(|(_, position)| &self.declarations[*position])
            .map(|matched| (Priority::new(matched), matched));
        gone.first_left(candidates).map(|(_, matched)| matched)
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
    fn apply(&mut self, target: PropertyId, winners: &Winners<'_>) {
        let initial = ComputedValues::initial();
        let mut matched = winners.of(target);
        let mut gone = RolledBack::default();
        let mut resolved;
        let value = loop {
            let value = match &matched.declaration.value {
                DeclaredValue::Pending(pending) => {
                    resolved = resolve_pending(pending, matched.declaration.property, self.custom);
                    &resolved
                },
                value => value,
            };
            let DeclaredValue::Revert(how) = value else {
                break value;
            };
            gone.take_out(&Priority::new(matched), *how);
            match winners.behind(target, &gone) {
                Some(behind) => matched = behind,
                None => return,
            }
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
            DeclaredValue::Revert(_) | DeclaredValue::Pending(_) => {
                unreachable!("the loop above settles both")
            },
        };
        self.computed.copy_property_from(target, source);
    }

    fn with_image_urls(&self, mut value: PropertyValue, source: Option<&str>) -> PropertyValue {
        match &mut value {
            PropertyValue::ImageList(images) => {
                images.map_urls(&|url| (self.resolve_image_url)(url, source));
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
