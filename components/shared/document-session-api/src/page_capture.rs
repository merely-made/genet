use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PageCaptureRequestId(u64);

impl PageCaptureRequestId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageCaptureScope {
    Viewport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageCaptureRequest {
    pub id: PageCaptureRequestId,
    pub scope: PageCaptureScope,
}

impl PageCaptureRequest {
    pub const fn viewport(id: PageCaptureRequestId) -> Self {
        Self {
            id,
            scope: PageCaptureScope::Viewport,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CssPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CssExtent {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageCaptureViewportFacts {
    pub css_scroll_origin: Option<CssPoint>,
    pub css_viewport_extent: Option<CssExtent>,
    pub output_width_pixels: u32,
    pub output_height_pixels: u32,
}

impl PageCaptureViewportFacts {
    pub const fn unknown_css(output_width_pixels: u32, output_height_pixels: u32) -> Self {
        Self {
            css_scroll_origin: None,
            css_viewport_extent: None,
            output_width_pixels,
            output_height_pixels,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageCaptureImageArtifact {
    Png(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageCaptureOutput {
    pub scope: PageCaptureScope,
    pub image: PageCaptureImageArtifact,
    pub viewport: PageCaptureViewportFacts,
    pub applied_page_scale: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_facts_keep_unobserved_css_explicit() {
        let facts = PageCaptureViewportFacts::unknown_css(1280, 720);
        assert_eq!(facts.css_scroll_origin, None);
        assert_eq!(facts.css_viewport_extent, None);
        assert_eq!(facts.output_width_pixels, 1280);
        assert_eq!(facts.output_height_pixels, 720);
    }

    #[test]
    fn viewport_request_keeps_the_host_minted_id() {
        let id = PageCaptureRequestId::new(42);
        let request = PageCaptureRequest::viewport(id);
        assert_eq!(request.id, id);
        assert_eq!(request.scope, PageCaptureScope::Viewport);
    }
}
