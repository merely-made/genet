use crate::ast::{ExternalDecl, StorageQualifier, StructDecl, TranslationUnit, TypeKind};

use super::{Severity, ShaderStage, WebGlDiagnostic, WebGlDiagnosticKind};

pub(super) fn check(
    tu: &TranslationUnit,
    stage: ShaderStage,
    limit: u32,
) -> Option<WebGlDiagnostic> {
    let mut first = None;
    let structs: Vec<_> = tu
        .decls
        .iter()
        .filter_map(|decl| match decl {
            ExternalDecl::Struct(decl) => Some(decl),
            _ => None,
        })
        .collect();
    let mut variables = UniformVariables {
        structs: &structs,
        rectangles: Vec::new(),
        components: 0,
        legacy: tu.effective_version() == 100,
    };
    for decl in &tu.decls {
        if let ExternalDecl::Global(global) = decl
            && global.storage == StorageQualifier::Uniform
            && global.ty.kind.sampler_type().is_none()
        {
            first.get_or_insert(global.span);
            variables.add(global.ty.kind, global.array_length.unwrap_or(1));
        }
    }

    let used = if variables.legacy {
        if fits_legacy(&mut variables.rectangles, limit) {
            return None;
        }
        limit.saturating_add(1)
    } else {
        let vectors = variables.components.div_ceil(4);
        if vectors <= limit {
            return None;
        }
        vectors
    };
    Some(WebGlDiagnostic {
        severity: Severity::Error,
        kind: WebGlDiagnosticKind::PackingLimitExceeded {
            class: match stage {
                ShaderStage::Vertex => "vertex uniform",
                ShaderStage::Fragment => "fragment uniform",
            },
            used,
            limit,
        },
        span: first,
    })
}

struct UniformVariables<'a> {
    structs: &'a [&'a StructDecl],
    rectangles: Vec<(u32, u32)>,
    components: u32,
    legacy: bool,
}

impl UniformVariables<'_> {
    fn add(&mut self, kind: TypeKind, count: u32) {
        if let TypeKind::Struct(index) = kind {
            if let Some(decl) = self.structs.get(index as usize) {
                for field in &decl.fields {
                    self.add(field.ty.kind, count);
                }
            }
            return;
        }
        let (columns, rows) = if let Some((columns, rows)) = kind.matrix_dimensions() {
            (columns, rows)
        } else {
            use TypeKind::*;
            match kind {
                Bool | Int | Uint | Float => (1, 1),
                Bvec2 | Ivec2 | Uvec2 | Vec2 => (1, 2),
                Bvec3 | Ivec3 | Uvec3 | Vec3 => (1, 3),
                Bvec4 | Ivec4 | Uvec4 | Vec4 => (1, 4),
                _ => return,
            }
        };
        if self.legacy {
            let width = if kind == TypeKind::Mat2 { 4 } else { rows };
            self.rectangles.push((width, columns.saturating_mul(count)));
        } else {
            let components = columns.saturating_mul(rows).saturating_mul(count);
            self.components = self.components.saturating_add(components);
        }
    }
}

fn fits_legacy(rectangles: &mut [(u32, u32)], capacity: u32) -> bool {
    rectangles.sort_unstable_by(|left, right| right.cmp(left));
    let mut top = 0u32;
    let mut top_right = 0u32;
    let mut top_last = 0u32;
    let mut bottom_right = capacity;
    for &(width, height) in rectangles.iter().take_while(|&&(width, _)| width > 1) {
        match width {
            4 | 3 if height <= capacity - top => {
                top += height;
                top_right = top;
                if width == 4 {
                    top_last = top;
                }
            },
            2 if height <= capacity - top => top += height,
            2 if height <= bottom_right - top_right => bottom_right -= height,
            _ => return false,
        }
    }

    let mut free = [
        capacity - top,
        capacity - top,
        bottom_right - top_right,
        bottom_right - top_last,
    ];
    for &(_, height) in rectangles.iter().skip_while(|&&(width, _)| width > 1) {
        let Some(column) = free.iter_mut().filter(|column| **column >= height).min() else {
            return false;
        };
        *column -= height;
    }
    true
}
