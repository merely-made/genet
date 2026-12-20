use euclid::Point2D;
use paint_types::units::{CSSPixel, DevicePoint, LayoutPoint};
use serde::{Deserialize, Serialize};

pub mod input_events;
pub mod webdriver_actions;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum WebViewPoint {
    Device(DevicePoint),
    Page(Point2D<f32, CSSPixel>),
}

impl From<DevicePoint> for WebViewPoint {
    fn from(point: DevicePoint) -> Self {
        Self::Device(point)
    }
}

impl From<LayoutPoint> for WebViewPoint {
    fn from(point: LayoutPoint) -> Self {
        Self::Page(Point2D::new(point.x, point.y))
    }
}
