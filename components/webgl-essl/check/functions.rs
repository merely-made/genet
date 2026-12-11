// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::collections::{HashMap, HashSet};

use crate::ast::{
    ExternalDecl, Param, ParamDirection, PrecisionQualifier, TranslationUnit, TypeKind,
};
use crate::constructors::ConstructorShape;
use crate::span::Span;
use crate::validate::ShaderStage;

use super::{
    TypeDiagnostic, TypeDiagnosticKind,
    registry::{LookupOutcome, Registry, Signature},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ArgumentType {
    pub kind: TypeKind,
    pub length: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FunctionFacts {
    pub calls: HashMap<Span, Span>,
    pub param_lengths: HashMap<Span, u32>,
}

#[derive(Clone)]
pub(super) struct Overload {
    pub signature: Signature,
    pub arguments: Vec<ArgumentType>,
    pub directions: Vec<ParamDirection>,
    qualifiers: Vec<(bool, Option<PrecisionQualifier>)>,
    return_precision: Option<PrecisionQualifier>,
    first: Span,
    prototype: bool,
    pub definition: Option<Span>,
}

pub(super) type Overloads = HashMap<String, Vec<Overload>>;

pub(super) fn visible(overload: &Overload, site: Span) -> bool {
    overload.first.start < site.start
}

pub(super) fn collect(
    tu: &TranslationUnit,
    stage: Option<ShaderStage>,
    registry: &Registry,
    lengths: &HashMap<Span, u32>,
    diagnostics: &mut Vec<TypeDiagnostic>,
) -> (Overloads, HashMap<Span, u32>) {
    let version = tu.effective_version();
    let mut functions = Overloads::new();
    let mut param_lengths = HashMap::new();
    let conflicts: HashSet<&str> = tu
        .decls
        .iter()
        .filter_map(|d| match d {
            ExternalDecl::Global(g) => Some(g.name.as_str()),
            ExternalDecl::Struct(s) => s.name.as_deref(),
            ExternalDecl::UniformBlock(b) => {
                b.instance.as_ref().map(|instance| instance.name.as_str())
            },
            _ => None,
        })
        .collect();
    let mut default_precision = HashMap::from([(
        TypeKind::Int,
        if stage == Some(ShaderStage::Vertex) {
            PrecisionQualifier::High
        } else {
            PrecisionQualifier::Medium
        },
    )]);
    if stage == Some(ShaderStage::Vertex) {
        default_precision.insert(TypeKind::Float, PrecisionQualifier::High);
    }
    for decl in &tu.decls {
        let (name, site, result, precision, params, is_definition) = match decl {
            ExternalDecl::Function(f) => (
                &f.name,
                f.name_span,
                f.return_ty.kind,
                f.precision,
                &f.params,
                true,
            ),
            ExternalDecl::FunctionPrototype(p) => (
                &p.name,
                p.name_span,
                p.return_ty.kind,
                p.precision,
                &p.params,
                false,
            ),
            ExternalDecl::Precision(p) => {
                default_precision.insert(p.ty.kind, p.qualifier);
                continue;
            },
            _ => continue,
        };
        let reason = |reason| TypeDiagnostic {
            kind: TypeDiagnosticKind::InvalidFunctionDeclaration {
                name: name.clone(),
                reason,
            },
            span: site,
        };
        let arguments: Vec<_> = params
            .iter()
            .map(|param| {
                let length = param.array_length.as_ref().and_then(|length| {
                    let folded = lengths
                        .get(&length.span())
                        .copied()
                        .or_else(|| {
                            length
                                .integer_literal()
                                .and_then(|value| u32::try_from(value).ok())
                        })
                        .filter(|&length| length != 0);
                    if let Some(length) = folded {
                        param_lengths.insert(param.span, length);
                    } else {
                        diagnostics.push(reason(
                            "array parameter needs a positive integral constant size",
                        ));
                    }
                    folded
                });
                ArgumentType {
                    kind: param.ty.kind,
                    length,
                }
            })
            .collect();
        let signature = Signature {
            params: arguments.iter().map(|arg| arg.kind).collect(),
            result,
        };
        let builtin = registry.lookup(name, &signature.params);
        if conflicts.contains(name.as_str()) {
            diagnostics.push(reason("name conflicts with another global declaration"));
        } else if name == "main"
            && !is_definition
            && (result != TypeKind::Void || !params.is_empty())
        {
            diagnostics.push(reason("main must have type void and no parameters"));
        } else if (version == 300 && !matches!(builtin, LookupOutcome::Unknown))
            || (arguments.iter().all(|arg| arg.length.is_none())
                && matches!(builtin, LookupOutcome::Match(_)))
        {
            diagnostics.push(reason("signature conflicts with a built-in function"));
        }
        let overloads = functions.entry(name.clone()).or_default();
        let directions: Vec<_> = params.iter().map(|param| param.direction).collect();
        let qualifiers: Vec<_> = params
            .iter()
            .map(
                |Param {
                     ty,
                     precision,
                     is_const,
                     ..
                 }| {
                    (
                        *is_const,
                        effective_precision(ty.kind, *precision, &default_precision),
                    )
                },
            )
            .collect();
        let return_precision = effective_precision(result, precision, &default_precision);
        if let Some(prior) = overloads
            .iter_mut()
            .find(|previous| previous.arguments == arguments)
        {
            if prior.signature.result != result
                || prior.directions != directions
                || prior.qualifiers != qualifiers
                || prior.return_precision != return_precision
            {
                diagnostics.push(reason(
                    "return type or parameter qualifiers do not match the earlier declaration",
                ));
            } else if is_definition {
                // The validator reports redefinitions, including those for non-first overloads.
                prior.definition.get_or_insert(site);
            } else if version == 100 && prior.prototype {
                diagnostics.push(reason("repeated ESSL 100 function prototype"));
            } else {
                prior.prototype = true;
            }
        } else {
            overloads.push(Overload {
                signature,
                arguments,
                directions,
                qualifiers,
                return_precision,
                first: site,
                prototype: !is_definition,
                definition: is_definition.then_some(site),
            });
        }
    }
    (functions, param_lengths)
}

fn effective_precision(
    kind: TypeKind,
    specified: Option<PrecisionQualifier>,
    defaults: &HashMap<TypeKind, PrecisionQualifier>,
) -> Option<PrecisionQualifier> {
    specified.or_else(|| {
        if kind.sampler_type().is_some() {
            return defaults
                .get(&kind)
                .copied()
                .or(Some(PrecisionQualifier::Low));
        }
        let element = ConstructorShape::of(kind)?.element();
        let family = if element == TypeKind::Uint {
            TypeKind::Int
        } else {
            element
        };
        defaults.get(&family).copied()
    })
}
