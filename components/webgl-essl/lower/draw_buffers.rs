// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! ESSL 100 GL_EXT_draw_buffers. All indexed writes use a private array,
//! exported on each return from main, just like ESSL 300 output arrays.

use super::*;
use crate::validate::modified_name;
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

pub(crate) fn check_draw_buffers(
    tu: &mut TranslationUnit,
    checked: &crate::check::CheckResult,
    constants: ShaderConstants,
) -> Result<(), LoweringError> {
    struct Writes<'a> {
        calls: &'a std::collections::HashSet<crate::Span>,
        indices: HashMap<crate::Span, i64>,
        count: i64,
        invalid: bool,
        broadcast: bool,
    }
    impl<'a> Visitor<'a> for Writes<'_> {
        fn visit_expr(&mut self, expr: &'a Expr, visit: Visit) -> Walk {
            if visit == Visit::Pre {
                self.broadcast |= modified_name(expr, self.calls) == Some("gl_FragColor");
                if let Expr::Index { base, index, .. } = expr
                    && matches!(&**base, Expr::Ident { name, .. } if name == "gl_FragData")
                    && let Some(value) = self.indices.get(&index.span())
                {
                    self.invalid |= !(0..self.count).contains(value);
                }
            }
            Walk::Continue
        }
    }
    let mut writes = Writes {
        calls: &checked.call_outputs,
        indices: constants::interface_indices(tu, &checked.types, constants),
        count: i64::from(constants.limits.locations.fragment_outputs),
        invalid: false,
        broadcast: false,
    };
    walk_translation_unit(&mut writes, tu);
    if writes.invalid {
        return Err(LoweringError::UnsupportedShape {
            what: "gl_FragData index outside gl_MaxDrawBuffers".into(),
        });
    }
    tu.broadcast_color = writes.broadcast;
    Ok(())
}

pub(super) fn register(
    b: &mut Builder,
    types: stage_io::StageTypes,
    arrays: &mut HashMap<(Word, u32), Word>,
    primary: Word,
    count: u32,
) -> Result<OutputBinding, LoweringError> {
    let count = stage_io::location_count(Some(count), 1)?;
    let vec4 = types.float_types[3];
    let ptr = b.type_pointer(None, StorageClass::Output, vec4);
    let mut vars = vec![primary];
    for index in 1..count {
        let var = b.variable(ptr, None, StorageClass::Output, None);
        b.decorate(var, Decoration::Location, [Operand::LiteralBit32(index)]);
        vars.push(var);
    }
    Ok(OutputBinding {
        vars,
        array: Some(stage_io::private_array(
            b,
            types,
            arrays,
            TypeKind::Vec4,
            vec4,
            count,
        )),
        kind: TypeKind::Vec4,
        storage: StorageClass::Output,
    })
}
