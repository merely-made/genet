/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::HashSet;

use crate::PreparedShader;
use crate::ast::{
    DEPTH_RANGE, DEPTH_RANGE_DECL, DEPTH_RANGE_FIELDS, Expr, ExternalDecl, LEGACY_FRAG_DATA_ZERO,
    StorageQualifier, TypeKind,
};
use crate::lower::EmittedUniformMember;
use crate::validate::modified_name;
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

use super::{
    ActiveAttribute, ActiveUniform, LinkedProgramPlan, LinkedProgramReflection, UniformShape,
    UniformStorage, reachable_names, reflect,
};

impl LinkedProgramReflection {
    pub(crate) fn record_activity(
        &mut self,
        vertex: &PreparedShader,
        fragment: &PreparedShader,
        plan: &LinkedProgramPlan,
        emitted: &[EmittedUniformMember],
    ) -> Result<(), ()> {
        let active_attributes = reachable_names(&vertex.tu, &vertex.reachable_globals, |storage| {
            matches!(storage, StorageQualifier::Attribute | StorageQualifier::In)
        });
        self.active_attributes = self
            .attributes
            .iter()
            .filter(|attribute| active_attributes.contains(attribute.name.as_str()))
            .map(|attribute| ActiveAttribute {
                name: attribute.name.clone(),
                kind: attribute.kind,
                location: attribute.location,
                size: 1,
            })
            .collect();

        let uniforms = |storage| storage == StorageQualifier::Uniform;
        let vertex_names = reachable_names(&vertex.tu, &vertex.reachable_globals, uniforms);
        let fragment_names = reachable_names(&fragment.tu, &fragment.reachable_globals, uniforms);
        self.sampler_stages = self
            .samplers
            .iter()
            .map(|s| {
                [
                    vertex_names.contains(s.name.as_str()),
                    fragment_names.contains(s.name.as_str()),
                ]
            })
            .collect();
        let mut active_uniforms = vertex_names;
        active_uniforms.extend(fragment_names);
        let mut active_layout: Vec<ActiveUniform> = Vec::new();
        for uniform in plan
            .uniforms
            .iter()
            .filter(|uniform| active_uniforms.contains(uniform.name.as_str()))
        {
            if let UniformShape::Structure { .. } = &uniform.shape {
                let paths = [vertex, fragment]
                    .into_iter()
                    .filter_map(|shader| structure_uses(shader, &uniform.name))
                    .flatten()
                    .map(Vec::as_slice)
                    .collect::<Vec<_>>();
                let logical_index = uniform.member_index.ok_or(())?;
                let layout = emitted
                    .iter()
                    .find(|field| field.logical_index == logical_index)
                    .ok_or(())?;
                let mut activity = StructureActivity {
                    root_member: layout.member_index,
                    paths: &paths,
                    uniforms: &mut active_layout,
                };
                activity.record(&uniform.shape, layout, &uniform.name, 0, &mut Vec::new())?;
                continue;
            }
            // The query identity comes from the linked emitted block or
            // linked sampler binding, never a parallel location allocator.
            let storage = if uniform.member_index.is_some() {
                let layout = self
                    .uniforms
                    .iter()
                    .find(|layout| layout.name == uniform.name)
                    .ok_or(())?;
                UniformStorage::Block {
                    member_index: layout.member_index,
                    byte_offset: layout.byte_offset,
                    array_stride: layout.array_stride,
                    matrix_stride: layout.matrix_stride,
                }
            } else {
                let Some(index) = self
                    .samplers
                    .iter()
                    .position(|sampler| sampler.name == uniform.name)
                else {
                    continue;
                };
                UniformStorage::Sampler {
                    sampler_index: index as u32,
                }
            };
            // Keep one GL array in reflection even though WGSL binds one
            // texture/sampler pair for each constant-indexed element.
            if let UniformStorage::Sampler { sampler_index } = storage
                && uniform.name.ends_with(']')
                && let Some((base, element)) = uniform.name.rsplit_once('[')
            {
                if element == "0]" {
                    let length = self.samplers[sampler_index as usize..].iter()
                        .take_while(|s| s.name.rsplit_once('[').is_some_and(|(n,_)| n == base))
                        .count();
                    active_layout.push(ActiveUniform {
                        name: uniform.name.clone(), kind: uniform.kind, size: 1,
                        array_length: Some(length as u32), storage,
                    });
                } else {
                    let entry = active_layout.last_mut().ok_or(())?;
                    entry.size += 1;
                }
                continue;
            }
            let size = uniform.array_length.map_or(1, |length| {
                array_extent(vertex, &uniform.name)
                    .max(array_extent(fragment, &uniform.name))
                    .clamp(1, length)
            });
            active_layout.push(ActiveUniform {
                name: if uniform.array_length.is_some() {
                    format!("{}[0]", uniform.name)
                } else {
                    uniform.name.clone()
                },
                kind: uniform.kind,
                size,
                array_length: uniform.array_length,
                storage,
            });
        }
        let depth_paths = [vertex, fragment]
            .into_iter()
            .filter_map(|shader| shader.reachable_struct_fields.get(&DEPTH_RANGE_DECL))
            .flatten();
        active_layout.extend(DEPTH_RANGE_FIELDS.into_iter().enumerate().filter_map(
            |(index, field)| {
                let used = depth_paths
                    .clone()
                    .any(|path| path.first().is_none_or(|&member| member == index as u32));
                used.then(|| ActiveUniform {
                    name: format!("{DEPTH_RANGE}.{field}"),
                    kind: TypeKind::Float,
                    size: 1,
                    array_length: None,
                    storage: UniformStorage::Builtin,
                })
            },
        ));
        self.active_uniforms = active_layout;

        let active_outputs =
            reachable_names(&fragment.tu, &fragment.reachable_globals, |storage| {
                storage == StorageQualifier::Out
            });
        self.fragment_outputs = reflect(&fragment.tu, fragment.stage)
            .outputs
            .into_iter()
            .filter(|output| active_outputs.contains(output.name.as_str()))
            .collect();
        if fragment.tu.effective_version() == 100 {
            let mut legacy = LegacyColorOutput {
                written: false,
                call_outputs: &fragment.call_outputs,
            };
            walk_translation_unit(&mut legacy, &fragment.tu);
            self.legacy_color_output = legacy.written;
            if legacy.written
                && let Some(count) = fragment.tu.draw_buffers
            {
                self.fragment_outputs.push(super::OutputBinding {
                    name: "gl_FragData".into(),
                    kind: TypeKind::Vec4,
                    location: 0,
                    array_length: Some(count),
                });
            }
        }
        Ok(())
    }
}

struct LegacyColorOutput<'a> {
    written: bool,
    call_outputs: &'a HashSet<crate::Span>,
}

impl<'tree> Visitor<'tree> for LegacyColorOutput<'_> {
    fn visit_expr(&mut self, expr: &'tree Expr, visit: Visit) -> Walk {
        if visit == Visit::Pre
            && matches!(
                modified_name(expr, self.call_outputs),
                Some("gl_FragColor" | "gl_FragData" | LEGACY_FRAG_DATA_ZERO)
            )
        {
            self.written = true;
        }
        if self.written {
            Walk::Skip
        } else {
            Walk::Continue
        }
    }
}

struct StructureActivity<'a> {
    root_member: u32,
    paths: &'a [&'a [u32]],
    uniforms: &'a mut Vec<ActiveUniform>,
}

impl StructureActivity<'_> {
    fn record(
        &mut self,
        shape: &UniformShape,
        emitted: &EmittedUniformMember,
        name: &str,
        parent_offset: u32,
        path: &mut Vec<u32>,
    ) -> Result<(), ()> {
        let byte_offset = parent_offset + emitted.offset;
        match shape {
            UniformShape::Structure { fields, .. } => {
                for (index, (field, shape)) in fields.iter().enumerate() {
                    let index = index as u32;
                    let layout = emitted
                        .fields
                        .iter()
                        .find(|field| field.logical_index == index)
                        .ok_or(())?;
                    path.push(index);
                    self.record(shape, layout, &format!("{name}.{field}"), byte_offset, path)?;
                    path.pop();
                }
            },
            UniformShape::Value(kind) if self.paths.iter().any(|used| path.starts_with(used)) => {
                self.uniforms.push(ActiveUniform {
                    name: name.into(),
                    kind: *kind,
                    size: 1,
                    array_length: None,
                    storage: UniformStorage::Block {
                        member_index: self.root_member,
                        byte_offset,
                        array_stride: None,
                        matrix_stride: emitted.matrix_stride,
                    },
                });
            },
            UniformShape::Value(_) => {},
        }
        Ok(())
    }
}

fn structure_uses<'a>(shader: &'a PreparedShader, name: &str) -> Option<&'a HashSet<Vec<u32>>> {
    shader.tu.decls.iter().find_map(|decl| match decl {
        ExternalDecl::Global(global)
            if global.name == name && global.storage == StorageQualifier::Uniform =>
        {
            shader.reachable_struct_fields.get(&global.name_span)
        },
        _ => None,
    })
}

fn array_extent(shader: &PreparedShader, name: &str) -> u32 {
    shader
        .tu
        .decls
        .iter()
        .find_map(|decl| match decl {
            ExternalDecl::Global(global)
                if global.name == name && global.storage == StorageQualifier::Uniform =>
            {
                shader.reachable_array_sizes.get(&global.name_span).copied()
            },
            _ => None,
        })
        .unwrap_or(0)
}
