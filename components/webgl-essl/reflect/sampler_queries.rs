// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::collections::HashSet;

use crate::ast::{Expr, SamplerClass, TranslationUnit, TypeKind};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

#[derive(Debug, Clone, PartialEq)]
pub struct SamplerBinding {
    pub name: String,
    /// Exact ESSL sampler type. See `TypeKind::sampler_type` for its
    /// texture-view dimension and sampled component class.
    pub kind: TypeKind,
    /// `@binding(N)` of the image variable.
    pub image_binding: u32,
    /// `@binding(N+1)` of the native sampler, or the shared state block
    /// at the first integer sampler binding for native integer images.
    pub sampler_binding: u32,
    /// Always `0` today; webgl-essl emits a single
    /// `@group(0)`.
    pub descriptor_set: u32,
}

pub(super) fn share_integer_state(samplers: &mut [SamplerBinding]) {
    let mut first = None;
    for sampler in samplers {
        if sampler
            .kind
            .sampler_type()
            .is_some_and(|kind| matches!(kind.class, SamplerClass::Sint | SamplerClass::Uint))
        {
            sampler.sampler_binding = *first.get_or_insert(sampler.sampler_binding);
        }
    }
}

/// A private, separate resource, not part of the user-visible uniform block.
#[derive(Debug, Clone, PartialEq)]
pub struct MipSizeTable {
    pub binding: u32,
    /// Linked sampler indices in the order of their extent rows.
    pub samplers: Vec<usize>,
}

impl MipSizeTable {
    // A native texture has u32 dimensions, so it has at most 32 mip levels.
    pub const LEVELS: u32 = u32::BITS;
}

pub(super) fn reflect(
    stages: [&TranslationUnit; 2],
    samplers: &[SamplerBinding],
    binding: u32,
) -> Option<MipSizeTable> {
    let mut queries = SizeQueries(HashSet::new());
    for stage in stages {
        walk_translation_unit(&mut queries, stage);
    }
    let samplers: Vec<_> = samplers
        .iter()
        .enumerate()
        .filter(|(_, sampler)| {
            queries.0.contains(sampler.name.as_str())
                && sampler.kind.sampler_type().is_some_and(|kind| {
                    matches!(kind.class, SamplerClass::Float | SamplerClass::Depth)
                })
        })
        .map(|(index, _)| index)
        .collect();
    (!samplers.is_empty()).then_some(MipSizeTable { binding, samplers })
}

struct SizeQueries<'a>(HashSet<&'a str>);

impl<'tree> Visitor<'tree> for SizeQueries<'tree> {
    fn visit_expr(&mut self, expr: &'tree Expr, visit: Visit) -> Walk {
        if visit == Visit::Pre
            && let Expr::Call { callee, args, .. } = expr
            && callee == "textureSize"
            && let [Expr::Ident { name, .. }, _] = args.as_slice()
        {
            self.0.insert(name);
        }
        Walk::Continue
    }
}
