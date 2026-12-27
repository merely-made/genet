use super::*;
pub(super) use crate::generated_image::is_generated_image;

pub(super) fn natural_size(
    image_sources: &dyn crate::ImageSourceLookup,
    url: &str,
) -> Option<(f32, f32)> {
    if let Some(vector) = image_sources.vector(url) {
        return Some(vector.intrinsic_size());
    }
    let image = image_sources.decoded(url)?;
    Some((image.width as f32, image.height as f32))
}

pub(super) struct GeneratedImage {
    pub(super) computed: ComputedValues,
    pub(super) block_style: BlockStyle,
    pub(super) style: Style,
    pub(super) size: (f32, f32),
}

pub(super) fn generated_image<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    image_sources: &dyn crate::ImageSourceLookup,
    box_id: BoxId,
    parent_font_size: f32,
) -> Option<GeneratedImage>
where
    Id: Copy + Eq + Hash,
{
    let BoxOrigin::Pseudo { owner, pseudo } = boxes[box_id].origin else {
        return None;
    };
    let computed = styles.generated_style(owner, pseudo)?.clone();
    let natural = styles
        .generated_image(owner, pseudo)
        .and_then(|url| natural_size(image_sources, url));
    let mut size = natural.unwrap_or_default();
    let (block_style, style) = if natural.is_some() {
        let font_size = font_size_px(&computed.font_size, parent_font_size);
        let mut style = to_taffy_style(&computed, boxes[box_id].flow, font_size);
        style.item_is_replaced = true;
        let mut block_style = to_block_style(boxes, styles, box_id, &computed, font_size);
        size = containment::natural_size_of(&block_style, size);
        apply_natural_ratio(&mut block_style, size, &computed);
        (block_style, style)
    } else {
        let style = Style {
            size: Size {
                width: Dimension::length(0.0),
                height: Dimension::length(0.0),
            },
            ..Style::default()
        };
        (anonymous_block_style(boxes, box_id), style)
    };
    Some(GeneratedImage {
        computed,
        block_style,
        style,
        size,
    })
}
