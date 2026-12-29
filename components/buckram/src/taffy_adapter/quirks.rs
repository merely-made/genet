use super::PhysicalOptionalSize;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct QuirksSpace {
    pub(super) percentage_height: Option<f32>,
    pub(super) html_content: PhysicalOptionalSize,
    pub(super) body_stretch: Option<(bool, f32)>,
}
