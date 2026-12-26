use livery::values::{DrawnGradient, Gradient, GradientRay, RampStop};
use paint_list_api::{
    ConicGradientItem, ConicGradientPayload, ExtendMode, GradientStop, LinearGradientItem,
    LinearGradientPayload, RadialGradientItem, RadialGradientPayload,
};

use super::*;

const LARGEST_DRAWN_TILE: f32 = 65_536.0;

pub(super) fn emit(list: &mut PaintBuilder<'_>, gradient: &Gradient, em: f32, tiles: Tiles) {
    let Some(drawn) = gradient.drawn(em, tiles.size.width, tiles.size.height) else {
        return;
    };
    let tiles = match &drawn {
        DrawnGradient::Solid(_) => tiles.joined_across().joined_down(),
        DrawnGradient::Ramp { ray, .. } => match ray {
            GradientRay::Line { from, to } if from[0] == to[0] => tiles.joined_across(),
            GradientRay::Line { from, to } if from[1] == to[1] => tiles.joined_down(),
            _ => tiles,
        },
    };
    if tiles.count() > MOST_SINGLE_TILES
        && tiles.touch()
        && let Some(key) = tile_picture(list, &drawn, tiles.size)
    {
        repeat_picture(list, key, &tiles);
        return;
    }
    let commands = tiles.places().map(|place| command(&drawn, place));
    list.commands.edit().extend(commands);
}

fn command(drawn: &DrawnGradient, place: LayoutRect) -> PaintCmd {
    let placement = CommonPlacement::new(place);
    let (tile_size, tile_spacing) = (place.size(), LayoutSize::zero());
    let at = |[x, y]: [f32; 2]| LayoutPoint::new(place.min.x + x, place.min.y + y);
    let (ray, repeats, stops) = match drawn {
        DrawnGradient::Solid(color) => {
            return PaintCmd::DrawRect(RectItem {
                placement,
                color: color_of(*color),
            });
        },
        DrawnGradient::Ramp {
            ray,
            repeats,
            stops,
        } => (ray, *repeats, stops),
    };
    let extend_mode = if repeats {
        ExtendMode::Repeat
    } else {
        ExtendMode::Clamp
    };
    let stops = stops
        .iter()
        .map(|stop| GradientStop {
            offset: stop.offset,
            color: color_of(stop.color),
        })
        .collect();
    match *ray {
        GradientRay::Line { from, to } => PaintCmd::DrawLinearGradient(LinearGradientItem {
            placement,
            gradient: LinearGradientPayload {
                start_point: at(from),
                end_point: at(to),
                extend_mode,
                stops,
            },
            tile_size,
            tile_spacing,
        }),
        GradientRay::Ring { center, radii } => PaintCmd::DrawRadialGradient(RadialGradientItem {
            placement,
            gradient: RadialGradientPayload {
                center: at(center),
                radius: LayoutSize::new(radii[0], radii[1]),
                extend_mode,
                stops,
            },
            tile_size,
            tile_spacing,
        }),
        GradientRay::Turn {
            center,
            from_degrees,
        } => PaintCmd::DrawConicGradient(ConicGradientItem {
            placement,
            gradient: ConicGradientPayload {
                center: at(center),
                angle: (from_degrees - 90.0).to_radians(),
                extend_mode: ExtendMode::Repeat,
                stops,
            },
            tile_size,
            tile_spacing,
        }),
    }
}

fn color_of([red, green, blue, alpha]: [f32; 4]) -> ColorF {
    ColorF::new(red, green, blue, alpha)
}

fn tile_picture(
    list: &mut PaintBuilder<'_>,
    drawn: &DrawnGradient,
    tile: LayoutSize,
) -> Option<ImageKey> {
    let [width, height] =
        [tile.width, tile.height].map(|side| (side * list.dots_per_pixel).round().max(1.0));
    (width * height <= LARGEST_DRAWN_TILE).then_some(())?;
    let mut data = Vec::with_capacity((width * height) as usize * 4);
    for row in 0..height as u32 {
        for column in 0..width as u32 {
            let x = (column as f32 + 0.5) / width * tile.width;
            let y = (row as f32 + 0.5) / height * tile.height;
            let color = color_at(drawn, x, y);
            data.extend(color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    let key = ImageKey::new(IdNamespace(0), list.images.len() as u32 + 1);
    list.images.push(ImageResource {
        key,
        width: width as u32,
        height: height as u32,
        data: std::sync::Arc::new(data),
    });
    Some(key)
}

fn color_at(drawn: &DrawnGradient, x: f32, y: f32) -> [f32; 4] {
    let (ray, repeats, stops) = match drawn {
        DrawnGradient::Solid(color) => return *color,
        DrawnGradient::Ramp {
            ray,
            repeats,
            stops,
        } => (ray, *repeats, stops),
    };
    let at = match *ray {
        GradientRay::Line { from, to } => {
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            ((x - from[0]) * dx + (y - from[1]) * dy) / (dx * dx + dy * dy)
        },
        GradientRay::Ring { center, radii } => {
            ((x - center[0]) / radii[0]).hypot((y - center[1]) / radii[1])
        },
        GradientRay::Turn {
            center,
            from_degrees,
        } => {
            let turned = (x - center[0]).atan2(center[1] - y).to_degrees() - from_degrees;
            turned.rem_euclid(360.0) / 360.0
        },
    };
    let at = if repeats {
        at.rem_euclid(1.0)
    } else {
        at.clamp(0.0, 1.0)
    };
    between(stops, at)
}

fn between(stops: &[RampStop], at: f32) -> [f32; 4] {
    let after = stops.partition_point(|stop| stop.offset <= at);
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return [0.0; 4];
    };
    if after == 0 {
        return first.color;
    }
    let (from, Some(to)) = (stops[after - 1], stops.get(after)) else {
        return last.color;
    };
    let share = (at - from.offset) / (to.offset - from.offset);
    let alpha = from.color[3] + (to.color[3] - from.color[3]) * share;
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let mixed = |index: usize| {
        let (start, end) = (
            from.color[index] * from.color[3],
            to.color[index] * to.color[3],
        );
        (start + (end - start) * share) / alpha
    };
    [mixed(0), mixed(1), mixed(2), alpha]
}
