use std::collections::HashSet;

use crate::ast::{Expr, SamplerClass, TranslationUnit, TypeKind};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

#[derive(Debug, Clone, PartialEq)]
pub struct SamplerBinding {
    pub name: String,
    pub kind: TypeKind,
    pub image_binding: u32,
    pub sampler_binding: u32,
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

#[derive(Debug, Clone, PartialEq)]
pub struct MipSizeTable {
    pub binding: u32,
    pub samplers: Vec<usize>,
}

impl MipSizeTable {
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
