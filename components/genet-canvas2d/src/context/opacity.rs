use kurbo::{Affine, Rect};
use netrender::vello_backends::surface::{
    SurfaceDraw, SurfaceItem, SurfaceLayer, SurfacePaint, SurfaceShape,
};
use peniko::{BlendMode, Compose, Mix};

use crate::color::Rgba;

pub(super) fn may_uncover(items: &[SurfaceItem]) -> bool {
    items.iter().any(|item| match item {
        SurfaceItem::PushLayer(layer) => !matches!(
            layer.blend.compose,
            Compose::SrcOver | Compose::SrcAtop | Compose::DestOver | Compose::Plus
        ),
        SurfaceItem::Draw(_) | SurfaceItem::PopLayer => false,
    })
}

pub(super) fn black_below((width, height): (u32, u32)) -> [SurfaceItem; 3] {
    let below = BlendMode::new(Mix::Normal, Compose::DestOver);
    [
        SurfaceItem::PushLayer(SurfaceLayer::new(below)),
        SurfaceItem::Draw(SurfaceDraw {
            shape: SurfaceShape::Rect(Rect::new(0.0, 0.0, width.into(), height.into())),
            paint: SurfacePaint::Solid(Rgba::BLACK.to_peniko()),
            transform: Affine::IDENTITY,
            paint_transform: Affine::IDENTITY,
        }),
        SurfaceItem::PopLayer,
    ]
}
