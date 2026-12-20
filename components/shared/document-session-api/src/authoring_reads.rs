use crate::session_engine::HostTarget;

pub type AuthoringQuad = [[f32; 2]; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxQuads {
    pub margin: Option<AuthoringQuad>,
    pub border: Option<AuthoringQuad>,
    pub padding: Option<AuthoringQuad>,
    pub content: Option<AuthoringQuad>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DomTextPosition {
    pub node: u64,
    pub byte: usize,
}

pub trait AuthoringReads {
    fn node_at_point(&self, point: [f32; 2]) -> Option<HostTarget>;
    fn box_quads(&self, node: u64) -> Vec<BoxQuads>;
    fn text_position_at_point(&self, point: [f32; 2]) -> Option<DomTextPosition>;
    fn caret_quad(&self, position: DomTextPosition) -> Option<AuthoringQuad>;
}
