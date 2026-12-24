use super::{transaction::lay_out_settled, *};
use crate::{
    principal_flow::propagate_viewport_overflow,
    style::{ContainerSizes, resolve_styles_in},
};

const MAX_ROUNDS: usize = 8;

pub fn resolve_container_query_styles<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    style_set: &StyleSet,
    device: &Device,
    interactions: &InteractionStates<D::NodeId>,
) -> Result<StylePlane<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let images = HashMap::new();
    contained_styles(dom, styles, style_set, device, interactions, &images, None)
}

pub fn resolve_container_query_styles_with_text_system<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    style_set: &StyleSet,
    device: &Device,
    interactions: &InteractionStates<D::NodeId>,
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Result<StylePlane<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    contained_styles(
        dom,
        styles,
        style_set,
        device,
        interactions,
        image_sources,
        Some(text),
    )
}

fn contained_styles<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    style_set: &StyleSet,
    device: &Device,
    interactions: &InteractionStates<D::NodeId>,
    image_sources: &dyn crate::ImageSourceLookup,
    mut text: Option<&mut TextSystem>,
) -> Result<StylePlane<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let viewport = device.viewport_sizes;
    let in_rounds = style_set.has_container_queries() || styles.waits_for_containers();
    let mut current = styles.clone();
    if let Some(text) = text.as_deref_mut() {
        current.measure_fonts(text, viewport);
    }
    if current.waits_for_containers() {
        current.resolve_containers(dom, viewport, &ContainerSizes::new());
    }
    propagate_viewport_overflow(dom, &mut current);
    if !in_rounds {
        return Ok(current);
    }
    let mut known = None;
    for _ in 0..MAX_ROUNDS {
        let sizes = measured_containers(
            dom,
            &current,
            (device.viewport_width, device.viewport_height),
            image_sources,
            text.as_deref_mut(),
        )?;
        if known.as_ref() == Some(&sizes) {
            break;
        }
        let mut next = resolve_styles_in(
            dom,
            style_set,
            device,
            interactions,
            Some(&sizes),
            text.as_deref_mut(),
        );
        propagate_viewport_overflow(dom, &mut next);
        let unchanged = next == current;
        current = next;
        if unchanged {
            break;
        }
        known = Some(sizes);
    }
    Ok(current)
}

pub(in crate::layout) fn settled_styles<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport: ViewportSizes,
    image_sources: &dyn crate::ImageSourceLookup,
    mut text: Option<&mut TextSystem>,
) -> Result<StylePlane<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut settled = styles.clone();
    if let Some(text) = text.as_deref_mut() {
        settled.measure_fonts(text, viewport);
    }
    if settled.waits_for_containers() {
        let mut fallback = settled.clone();
        fallback.resolve_containers(dom, viewport, &ContainerSizes::new());
        propagate_viewport_overflow(dom, &mut fallback);
        let sizes = measured_containers(
            dom,
            &fallback,
            (viewport.dynamic.width, viewport.dynamic.height),
            image_sources,
            text,
        )?;
        settled.resolve_containers(dom, viewport, &sizes);
    }
    propagate_viewport_overflow(dom, &mut settled);
    Ok(settled)
}

fn measured_containers<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_size: (f32, f32),
    image_sources: &dyn crate::ImageSourceLookup,
    text: Option<&mut TextSystem>,
) -> Result<ContainerSizes<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let (width, height) = viewport_size;
    let fragments = match text {
        Some(text) => lay_out_settled(dom, styles, viewport_size, text, image_sources)?,
        None => layout_impl(dom, styles, width, height, image_sources)?,
    };
    Ok(styles
        .containers()
        .filter_map(|(id, style)| {
            let boxes = fragments.boxes();
            let principal = boxes.principal_box(id)?;
            let fragment = fragments.principal_fragment(id)?;
            takes_size_containment(&boxes[principal].display)
                .then(|| (id, content_box_size(style, fragment)))
        })
        .collect())
}

fn takes_size_containment(display: &DisplayRole) -> bool {
    display.generation == BoxGeneration::Normal
        && display.inside != Some(DisplayInside::Table)
        && matches!(
            display.internal_table,
            None | Some(InternalTableRole::Caption)
        )
        && (display.outside, display.inside)
            != (Some(DisplayOutside::Inline), Some(DisplayInside::Flow))
}
