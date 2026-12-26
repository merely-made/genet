// Copyright 2021 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text shaping implementation using `harfrust`for shaping
//! and `icu` for text analysis.

#[cfg(feature = "font-diagnostic")]
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;
use core::ops::RangeInclusive;
use harfrust::ShapeOptions;

use super::layout::Layout;
use super::resolve::{ResolveContext, Resolved, ResolvedStyle};
use super::style::{Brush, FontFeature, FontVariation, Tag};
use crate::analysis::cluster::{Char, CharCluster, Status};
use crate::analysis::{AnalysisDataSources, CharInfo};
use crate::convert::script_to_harfrust;
#[cfg(feature = "font-diagnostic")]
use crate::font_diagnostic::{
    FontDiagnosticCandidate, FontDiagnosticCandidateStatus, FontDiagnosticEvent,
};
use crate::inline_box::InlineBox;
use crate::lru_cache::LruCache;
use crate::util::nearly_eq;
use crate::{FontData, convert};
use fontique::Language;
use icu_properties::props::Script;

use fontique::{self, Query, QueryFamily, QueryFont};

mod cache;

pub(crate) struct ShapeContext {
    shape_data_cache: LruCache<cache::ShapeDataKey, harfrust::Font>,
    shape_instance_cache: LruCache<cache::ShapeInstanceId, harfrust::Font>,
    shape_plan_cache: LruCache<cache::ShapePlanId, harfrust::ShapePlan>,
    unicode_buffer: Option<harfrust::Buffer>,
    features: Vec<harfrust::Feature>,
    variations: Vec<FontVariation>,
    char_cluster: CharCluster,
}

impl Default for ShapeContext {
    fn default() -> Self {
        const MAX_ENTRIES: usize = 16;
        Self {
            shape_data_cache: LruCache::new(MAX_ENTRIES),
            shape_instance_cache: LruCache::new(MAX_ENTRIES),
            shape_plan_cache: LruCache::new(MAX_ENTRIES),
            unicode_buffer: Some(harfrust::Buffer::new()),
            features: Vec::new(),
            variations: Vec::new(),
            char_cluster: CharCluster::default(),
        }
    }
}

struct Item {
    style_index: u16,
    size: f32,
    script: Script,
    level: u8,
    locale: Option<Language>,
    language_system: Option<Tag>,
    variations: Resolved<FontVariation>,
    features: Resolved<FontFeature>,
    kerning: Option<bool>,
    word_spacing: f32,
    letter_spacing: f32,
    orientation: crate::GlyphOrientation,
    central_baseline: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn shape_text<'a, B: Brush>(
    rcx: &'a ResolveContext,
    mut fq: Query<'a>,
    styles: &'a [ResolvedStyle<B>],
    inline_boxes: &[InlineBox],
    infos: &[(CharInfo, u16)],
    levels: &[u8],
    scx: &mut ShapeContext,
    mut text: &str,
    layout: &mut Layout<B>,
    analysis_data_sources: &AnalysisDataSources,
) {
    // If we have both empty text and no inline boxes, shape with a fake space
    // to generate metrics that can be used to size a cursor.
    if text.is_empty() && inline_boxes.is_empty() {
        text = " ";
    }
    // Do nothing if there is no text or styles (there should always be a default style)
    if text.is_empty() || styles.is_empty() {
        // Process any remaining inline boxes whose index is greater than the length of the text
        for box_idx in 0..inline_boxes.len() {
            // Push the box to the list of items
            layout.data.push_inline_box(box_idx);
        }
        return;
    }

    // Setup mutable state for iteration
    let initial_style_index = infos.first().map_or(0, |(_, style_index)| *style_index);
    let mut style = &styles[initial_style_index as usize];
    let first_script = infos
        .iter()
        .map(|x| x.0.script)
        .find(|&script| real_script(script))
        .unwrap_or(Script::Latin);
    let mut item = Item {
        style_index: initial_style_index,
        size: style.font_size,
        level: levels.first().copied().unwrap_or(0),
        script: first_script,
        locale: style.locale,
        language_system: style.font_language_system,
        variations: style.font_variations,
        features: style.font_features,
        kerning: style.font_kerning,
        word_spacing: style.word_spacing,
        letter_spacing: style.letter_spacing,
        orientation: text
            .chars()
            .zip(infos)
            .find_map(|(ch, (info, _))| {
                crate::orientation::char_orientation(
                    style.text_orientation,
                    ch,
                    info.grapheme_cluster_break,
                    if real_script(info.script) {
                        info.script
                    } else {
                        first_script
                    },
                )
            })
            .unwrap_or_default(),
        central_baseline: style
            .central_baseline
            .unwrap_or(style.text_orientation.uses_central_baseline()),
    };

    let mut char_range = 0..0;
    let mut text_range = 0..0;

    let mut inline_box_iter = inline_boxes.iter().enumerate();
    let mut current_box = inline_box_iter.next();

    // Iterate over characters in the text
    for ((char_index, (byte_index, ch)), (info, style_index)) in
        text.char_indices().enumerate().zip(infos)
    {
        let mut break_run = false;
        let mut script = info.script;
        if !real_script(script) {
            script = item.script;
        }
        let level = levels.get(char_index).copied().unwrap_or(0);
        if item.style_index != *style_index {
            item.style_index = *style_index;
            style = &styles[*style_index as usize];
            if !nearly_eq(style.font_size, item.size)
                || style.locale != item.locale
                || style.font_language_system != item.language_system
                || style.font_variations != item.variations
                || style.font_features != item.features
                || style.font_kerning != item.kerning
                || !nearly_eq(style.letter_spacing, item.letter_spacing)
                || !nearly_eq(style.word_spacing, item.word_spacing)
            {
                break_run = true;
            }
        }

        if level != item.level || script != item.script {
            break_run = true;
        }
        let orientation = crate::orientation::char_orientation(
            style.text_orientation,
            ch,
            info.grapheme_cluster_break,
            script,
        )
        .unwrap_or(item.orientation);
        let central_baseline = style
            .central_baseline
            .unwrap_or(style.text_orientation.uses_central_baseline());
        if orientation != item.orientation || central_baseline != item.central_baseline {
            break_run = true;
        }

        // Check if there is an inline box at this index
        // Note:
        //   - We loop because there may be multiple boxes at this index
        //   - We do this *before* processing the text run because we need to know whether we should
        //     break the run due to the presence of an inline box.
        let mut deferred_boxes: Option<RangeInclusive<usize>> = None;
        while let Some((box_idx, inline_box)) = current_box {
            if inline_box.index == byte_index {
                break_run = true;
                if let Some(boxes) = &mut deferred_boxes {
                    deferred_boxes = Some((*boxes.start())..=box_idx);
                } else {
                    deferred_boxes = Some(box_idx..=box_idx);
                };
                // Update the current box to the next box
                current_box = inline_box_iter.next();
            } else {
                break;
            }
        }

        if break_run && !text_range.is_empty() {
            shape_item(
                &mut fq,
                rcx,
                styles,
                &item,
                scx,
                text,
                &text_range,
                &char_range,
                infos,
                layout,
                analysis_data_sources,
            );
            item.size = style.font_size;
            item.level = level;
            item.script = script;
            item.locale = style.locale;
            item.language_system = style.font_language_system;
            item.variations = style.font_variations;
            item.features = style.font_features;
            item.kerning = style.font_kerning;
            item.word_spacing = style.word_spacing;
            item.letter_spacing = style.letter_spacing;
            item.orientation = orientation;
            item.central_baseline = central_baseline;
            text_range.start = text_range.end;
            char_range.start = char_range.end;
        }

        if let Some(deferred_boxes) = deferred_boxes {
            for box_idx in deferred_boxes {
                layout.data.push_inline_box(box_idx);
            }
        }

        text_range.end += ch.len_utf8();
        char_range.end += 1;
    }

    if !text_range.is_empty() {
        shape_item(
            &mut fq,
            rcx,
            styles,
            &item,
            scx,
            text,
            &text_range,
            &char_range,
            infos,
            layout,
            analysis_data_sources,
        );
    }

    // Process any remaining inline boxes whose index is greater than the length of the text
    if let Some((box_idx, _inline_box)) = current_box {
        layout.data.push_inline_box(box_idx);
    }
    for (box_idx, _inline_box) in inline_box_iter {
        layout.data.push_inline_box(box_idx);
    }
}

// Rebuilds the provided `char_cluster` in-place using the existing allocation
// for the given grapheme `segment_text`, consuming items from `item_infos_iter`.
fn fill_cluster_in_place(
    segment_text: &str,
    item_infos_iter: &mut core::slice::Iter<'_, (CharInfo, u16)>,
    code_unit_offset_in_string: &mut usize,
    char_cluster: &mut CharCluster,
) {
    // Reset cluster but keep allocation
    char_cluster.clear();

    let mut force_normalize = false;
    let mut is_emoji_or_pictograph = false;
    let mut map_len: u8 = 0;
    let start = *code_unit_offset_in_string as u32;

    for ((_, ch), (info, style_index)) in segment_text.char_indices().zip(item_infos_iter.by_ref())
    {
        force_normalize |= info.force_normalize();
        // TODO - make emoji detection more complete, as per (except using composite Trie tables as
        //  much as possible:
        //  https://github.com/conor-93/parley/blob/4637d826732a1a82bbb3c904c7f47a16a21cceec/parley/src/shape/mod.rs#L221-L269
        is_emoji_or_pictograph |= info.is_emoji_or_pictograph();
        *code_unit_offset_in_string += ch.len_utf8();

        // TODO: Explore ignoring other modifiers in determining `contributes_to_shaping`:
        //  regional indicators, subdivision flag tag sequences, skin tone modifiers
        //  See also: https://github.com/google/emoji-segmenter

        // If the color emoji has a non-printing variation selector, ignore the variation selector.
        // Its presentation depends on the platform and font.
        //
        // e.g.
        //  - `U+270C + U+FE0F`: `✌`, force basic presentation
        //  - `U+270C + U+FE0F`: `✌️`, force emoji presentation
        //
        // <https://www.unicode.org/reports/tr37/>
        let is_emoji_with_non_printing_variation_selector =
            is_emoji_or_pictograph && info.is_variation_selector();

        let contributes_to_shaping =
            info.contributes_to_shaping() && !is_emoji_with_non_printing_variation_selector;
        if contributes_to_shaping {
            map_len += 1;
        }

        char_cluster.chars.push(Char {
            ch,
            contributes_to_shaping,
            glyph_id: 0,
            style_index: *style_index,
        });
    }

    // Finalize cluster metadata
    let end = *code_unit_offset_in_string as u32;
    char_cluster.is_emoji = is_emoji_or_pictograph;
    char_cluster.map_len = map_len;
    char_cluster.start = start;
    char_cluster.end = end;
    char_cluster.force_normalize = force_normalize;
}

fn shape_item<'a, B: Brush>(
    fq: &mut Query<'a>,
    rcx: &'a ResolveContext,
    styles: &'a [ResolvedStyle<B>],
    item: &Item,
    scx: &mut ShapeContext,
    text: &str,
    text_range: &core::ops::Range<usize>,
    char_range: &core::ops::Range<usize>,
    infos: &[(CharInfo, u16)],
    layout: &mut Layout<B>,
    analysis_data_sources: &AnalysisDataSources,
) {
    let item_text = &text[text_range.clone()];
    let item_infos = &infos[char_range.start..char_range.end]; // Only process current item
    let first_style_index = item_infos[0].1;
    let fb_script = convert::script_to_fontique(item.script, analysis_data_sources);
    let mut font_selector =
        FontSelector::new(fq, rcx, styles, first_style_index, fb_script, item.locale);

    let grapheme_cluster_boundaries = analysis_data_sources
        .grapheme_segmenter()
        .segment_str(item_text);
    let mut item_infos_iter = item_infos.iter();
    let mut code_unit_offset_in_string = text_range.start;
    let char_cluster = &mut scx.char_cluster;

    // Build an iterator of boundaries and consume the first segment to seed the loop
    let mut boundaries_iter = grapheme_cluster_boundaries.skip(1);
    let mut last_boundary = 0_usize;
    let Some(mut current_boundary) = boundaries_iter.next() else {
        return; // No clusters
    };

    fill_cluster_in_place(
        &item_text[last_boundary..current_boundary],
        &mut item_infos_iter,
        &mut code_unit_offset_in_string,
        char_cluster,
    );

    let mut current_font = font_selector.select_font(char_cluster, analysis_data_sources);

    // Main segmentation loop (based on swash shape_clusters) - only within current item
    while let Some(font) = current_font.take() {
        // Collect all clusters for this font segment
        let cluster_range = char_cluster.range();
        let segment_start_offset = cluster_range.start as usize - text_range.start;
        let mut segment_end_offset = cluster_range.end as usize - text_range.start;

        for next_boundary in boundaries_iter.by_ref() {
            // Build next cluster in-place
            last_boundary = current_boundary;
            current_boundary = next_boundary;
            fill_cluster_in_place(
                &item_text[last_boundary..current_boundary],
                &mut item_infos_iter,
                &mut code_unit_offset_in_string,
                char_cluster,
            );

            if let Some(next_font) = font_selector.select_font(char_cluster, analysis_data_sources)
            {
                if next_font != font {
                    current_font = Some(next_font);
                    break;
                } else {
                    // Same font - add to current segment
                    segment_end_offset = char_cluster.range().end as usize - text_range.start;
                }
            } else {
                // No font determined, continue to next cluster
                continue;
            }
        }

        // Shape this font segment with harfrust
        let segment_text = &item_text[segment_start_offset..segment_end_offset];
        // Shape the entire segment text including newlines
        // The line breaking algorithm will handle newlines automatically

        // Create harfrust font
        let base_font = scx.shape_data_cache.entry(
            cache::ShapeDataKey::new(font.font.blob.id(), font.font.index),
            || {
                let (data, _) = font.font.blob.clone().into_raw_parts();
                // TODO: How do we want to handle errors like this?
                harfrust::Font::new(data, font.font.index).unwrap()
            },
        );
        collect_variations(
            &mut scx.variations,
            &font.font,
            rcx.variations(item.variations),
        );
        let variations = (!scx.variations.is_empty()).then_some(&scx.variations[..]);
        let instance = scx.shape_instance_cache.entry(
            cache::ShapeInstanceKey::new(
                font.font.blob.id(),
                font.font.index,
                &font.font.synthesis,
                variations,
            ),
            || {
                base_font
                    .instance_builder()
                    .variations(variations_iter(&font.font.synthesis, variations))
                    .build()
            },
        );

        let direction = if item.orientation == crate::GlyphOrientation::Upright {
            harfrust::Direction::TopToBottom
        } else if item.level & 1 != 0 {
            harfrust::Direction::RightToLeft
        } else {
            harfrust::Direction::LeftToRight
        };
        let hb_script = script_to_harfrust(fb_script);
        let declaration = font.font.declaration.as_deref();
        let language_system = item
            .language_system
            .or_else(|| declaration.and_then(|face| face.language_system));
        let language = match language_system {
            Some(tag) => harfrust::Language::from_tag(harfrust::Tag::new(&tag.to_bytes())),
            None => item
                .locale
                .as_ref()
                .and_then(|lang| lang.language().parse::<harfrust::Language>().ok()),
        };
        scx.features.clear();
        let declared_features = declaration.map_or(&[][..], |face| &face.features[..]);
        let kerning = item.kerning.map(|on| {
            let tag = match item.orientation {
                crate::GlyphOrientation::Upright => b"vkrn",
                _ => b"kern",
            };
            FontFeature::new(Tag::new(tag), u16::from(on))
        });
        let item_features = rcx.features(item.features).unwrap_or(&[]);
        for feature in declared_features
            .iter()
            .chain(&kerning)
            .chain(item_features)
        {
            scx.features.push(harfrust::Feature::new(
                harfrust::Tag::new(&feature.tag.to_bytes()),
                feature.value as u32,
                ..,
            ));
        }
        let shaper_plan = scx.shape_plan_cache.entry(
            cache::ShapePlanKey::new(
                font.font.blob.id(),
                font.font.index,
                &font.font.synthesis,
                direction,
                hb_script,
                language.clone(),
                &scx.features,
                variations,
            ),
            || {
                harfrust::ShapePlan::new(
                    instance,
                    direction,
                    Some(hb_script),
                    language.as_ref(),
                    &scx.features,
                )
            },
        );

        // Prepare harfrust buffer
        let mut buffer = mem::take(&mut scx.unicode_buffer).unwrap();
        buffer.clear();

        // Use the entire segment text including newlines
        buffer.reserve(segment_text.len());
        for (i, ch) in segment_text.chars().enumerate() {
            // Ensure that each cluster's index matches the index into `infos`. This is required
            // for efficient cluster lookup within `data.rs`.
            //
            // In other words, instead of using `buffer.push_str`, which iterates `segment_text`
            // with `char_indices`, push each char individually via `.chars` with a cluster index
            // that matches its `infos` counterpart. This allows us to lookup `infos` via cluster
            // index in `data.rs`.
            buffer.push(ch.into(), i as u32);
        }

        buffer.set_direction(direction);

        buffer.set_script(Some(hb_script));
        buffer.set_language(language);

        harfrust::shape(
            &harfrust::ShaperFont::new(instance),
            &mut buffer,
            ShapeOptions::new()
                .plan(Some(shaper_plan))
                .features(&scx.features)
                .point_size(Some(
                    declaration.map_or(item.size, |face| face.used_size(item.size)),
                )),
        )
        .expect("buffer direction and script match the shape plan");

        // Extract relevant CharInfo slice for this segment
        let char_start = char_range.start + item_text[..segment_start_offset].chars().count();
        let segment_char_start = char_start - char_range.start;
        let segment_char_count = segment_text.chars().count();
        let segment_infos =
            &item_infos[segment_char_start..(segment_char_start + segment_char_count)];

        let coords = instance.normalized_coords();
        let axes = if coords.iter().any(|coord| coord.to_bits() != 0) {
            variations_iter(&font.font.synthesis, variations)
                .map(|axis| FontVariation::new(Tag::new(&axis.tag.to_be_bytes()), axis.value))
                .collect()
        } else {
            Arc::default()
        };

        // Push harfrust-shaped run for the entire segment
        layout.data.push_run(
            FontData::new(font.font.blob.clone(), font.font.index),
            item.size,
            declaration,
            font.attrs,
            font.font.synthesis,
            &buffer,
            item.level,
            item.style_index,
            item.word_spacing,
            item.letter_spacing,
            segment_text,
            segment_infos,
            (text_range.start + segment_start_offset)..(text_range.start + segment_end_offset),
            coords,
            axes,
            item.orientation,
            item.central_baseline,
        );

        // Replace buffer to reuse allocation in next iteration.
        scx.unicode_buffer = Some(buffer);
    }
}

fn real_script(script: Script) -> bool {
    script != Script::Common && script != Script::Unknown && script != Script::Inherited
}

fn collect_variations(
    variations: &mut Vec<FontVariation>,
    font: &QueryFont,
    item: Option<&[FontVariation]>,
) {
    variations.clear();
    if let Some(face) = &font.declaration {
        variations.extend_from_slice(&face.variations);
    }
    variations.extend(
        font.synthesis
            .optical_size()
            .map(|size| FontVariation::new(crate::setting::Tag::new(b"opsz"), size)),
    );
    variations.extend_from_slice(item.unwrap_or(&[]));
}

fn variations_iter<'a>(
    synthesis: &'a fontique::Synthesis,
    item: Option<&'a [FontVariation]>,
) -> impl Iterator<Item = harfrust::font::Variation> + 'a {
    synthesis
        .variation_settings()
        .iter()
        .map(|(tag, value)| harfrust::font::Variation {
            tag: *tag,
            value: *value,
        })
        .chain(
            item.unwrap_or(&[])
                .iter()
                .map(|variation| harfrust::font::Variation {
                    tag: harfrust::Tag::new(&variation.tag.to_bytes()),
                    value: variation.value,
                }),
        )
}

struct FontSelector<'a, 'b, B: Brush> {
    query: &'b mut Query<'a>,
    fonts_id: Option<usize>,
    rcx: &'a ResolveContext,
    styles: &'a [ResolvedStyle<B>],
    style_index: u16,
    attrs: fontique::Attributes,
    variations: &'a [FontVariation],
    features: &'a [FontFeature],
    fallback_key: fontique::FallbackKey,
}

impl<'a, 'b, B: Brush> FontSelector<'a, 'b, B> {
    fn new(
        query: &'b mut Query<'a>,
        rcx: &'a ResolveContext,
        styles: &'a [ResolvedStyle<B>],
        style_index: u16,
        fb_script: fontique::Script,
        locale: Option<Language>,
    ) -> Self {
        let style = &styles[style_index as usize];
        let fonts_id = style.font_family.id();
        let fonts = rcx.stack(style.font_family).unwrap_or(&[]);
        let attrs = style.font_attributes();
        let variations = rcx.variations(style.font_variations).unwrap_or(&[]);
        let features = rcx.features(style.font_features).unwrap_or(&[]);
        query.set_families(fonts.iter().copied());

        let fallback_key = fontique::FallbackKey::new(fb_script, locale.as_ref());
        query.set_attributes(attrs);

        Self {
            query,
            fonts_id: Some(fonts_id),
            rcx,
            styles,
            style_index,
            attrs,
            variations,
            features,
            fallback_key,
        }
    }

    fn select_font(
        &mut self,
        cluster: &mut CharCluster,
        analysis_data_sources: &AnalysisDataSources,
    ) -> Option<SelectedFont> {
        let style_index = cluster.style_index();
        let is_emoji = cluster.is_emoji;
        if style_index != self.style_index || is_emoji || self.fonts_id.is_none() {
            self.style_index = style_index;
            let style = &self.styles[style_index as usize];

            let fonts_id = style.font_family.id();
            let fonts = self.rcx.stack(style.font_family).unwrap_or(&[]);
            let fonts = fonts.iter().copied().map(QueryFamily::Id);
            if is_emoji {
                use core::iter::once;
                let emoji_family = QueryFamily::Generic(fontique::GenericFamily::Emoji);
                self.query.set_families(fonts.chain(once(emoji_family)));
                self.fonts_id = None;
            } else if self.fonts_id != Some(fonts_id) {
                self.query.set_families(fonts);
                self.fonts_id = Some(fonts_id);
            }

            let attrs = style.font_attributes();
            if self.attrs != attrs {
                self.query.set_attributes(attrs);
                self.attrs = attrs;
            }
            self.variations = self.rcx.variations(style.font_variations).unwrap_or(&[]);
            self.features = self.rcx.features(style.font_features).unwrap_or(&[]);
        }
        let mut selected_font = None;
        let mut standing = Standing::Unset;
        #[cfg(feature = "font-diagnostic")]
        let mut diagnostic = crate::font_diagnostic::construct_if_capturing(|| {
            #[cfg(test)]
            crate::font_diagnostic::note_event_construction();
            FontDiagnosticEvent {
                cluster: cluster.chars.iter().map(|ch| ch.ch).collect(),
                fallback_script: self.fallback_key.script().to_bytes(),
                candidates: Vec::new(),
                selected_candidate: None,
            }
        });
        macro_rules! try_fonts {
            ($matches:ident) => {{
                let mut complete = false;
                self.query.$matches(|font: &QueryFont| {
                    let charmap = core::cell::OnceCell::new();
                    let map_status = cluster.map(
                        |ch| {
                            if !font.covers(ch) {
                                return 0;
                            }
                            charmap
                                .get_or_init(|| font.charmap())
                                .as_ref()
                                .and_then(|charmap| charmap.map(ch))
                                .map(|g| {
                                    // HACK: in reality, we're only computing coverage, so
                                    // we only care about whether the font  has a mapping
                                    // for a particular glyph. Any non-zero value indicates
                                    // the existence of a glyph so we can simplify this
                                    // without a fallible conversion from u32 to u16.
                                    (g != 0) as u16
                                })
                                .unwrap_or_default()
                        },
                        analysis_data_sources,
                    );
                    if matches!(charmap.get(), Some(None)) {
                        #[cfg(feature = "font-diagnostic")]
                        if let Some(diagnostic) = diagnostic.as_mut() {
                            diagnostic.candidates.push(FontDiagnosticCandidate {
                                family: format!("{:?}", font.family),
                                index: font.index,
                                status: FontDiagnosticCandidateStatus::NoCharmap,
                            });
                        }
                        return fontique::QueryStatus::Continue;
                    }
                    #[cfg(feature = "font-diagnostic")]
                    let candidate_index = diagnostic.as_ref().map(|event| event.candidates.len());
                    #[cfg(feature = "font-diagnostic")]
                    if let Some(diagnostic) = diagnostic.as_mut() {
                        diagnostic.candidates.push(FontDiagnosticCandidate {
                            family: format!("{:?}", font.family),
                            index: font.index,
                            status: match map_status {
                                Status::Complete => FontDiagnosticCandidateStatus::Complete,
                                Status::Keep => FontDiagnosticCandidateStatus::Keep,
                                Status::Discard => FontDiagnosticCandidateStatus::Discard,
                            },
                        });
                    }

                    match map_status {
                        Status::Complete => {
                            complete = true;
                            selected_font = Some(SelectedFont {
                                font: font.clone(),
                                attrs: self.attrs,
                            });
                            #[cfg(feature = "font-diagnostic")]
                            {
                                if let Some(diagnostic) = diagnostic.as_mut() {
                                    diagnostic.selected_candidate = candidate_index;
                                }
                            }
                            fontique::QueryStatus::Stop
                        },
                        Status::Keep => {
                            standing = Standing::Partial;
                            selected_font = Some(SelectedFont {
                                font: font.clone(),
                                attrs: self.attrs,
                            });
                            #[cfg(feature = "font-diagnostic")]
                            {
                                if let Some(diagnostic) = diagnostic.as_mut() {
                                    diagnostic.selected_candidate = candidate_index;
                                }
                            }
                            fontique::QueryStatus::Continue
                        },
                        Status::Discard => {
                            let offered = if font.covers(' ') {
                                Standing::FirstAvailable
                            } else {
                                Standing::Excluded
                            };
                            if offered > standing {
                                standing = offered;
                                selected_font = Some(SelectedFont {
                                    font: font.clone(),
                                    attrs: self.attrs,
                                });
                                #[cfg(feature = "font-diagnostic")]
                                {
                                    if let Some(diagnostic) = diagnostic.as_mut() {
                                        diagnostic.selected_candidate = candidate_index;
                                    }
                                }
                            }
                            fontique::QueryStatus::Continue
                        },
                    }
                });
                complete
            }};
        }
        let complete = try_fonts!(matches_primary_with);
        self.query
            .want_awaited(cluster.chars.iter().map(|ch| ch.ch));
        if !complete {
            let fallback_text: String = cluster.chars.iter().map(|ch| ch.ch).collect();
            self.query
                .set_fallbacks_for_text(self.fallback_key, &fallback_text);
            let _ = try_fonts!(matches_fallbacks_with);
        }
        #[cfg(feature = "font-diagnostic")]
        if let Some(diagnostic) = diagnostic {
            crate::font_diagnostic::record(diagnostic);
        }
        selected_font
    }
}

#[derive(PartialEq, PartialOrd)]
enum Standing {
    Unset,
    Excluded,
    FirstAvailable,
    Partial,
}

struct SelectedFont {
    font: QueryFont,
    attrs: fontique::Attributes,
}

impl PartialEq for SelectedFont {
    fn eq(&self, other: &Self) -> bool {
        self.font.family == other.font.family && self.font.synthesis == other.font.synthesis
    }
}
