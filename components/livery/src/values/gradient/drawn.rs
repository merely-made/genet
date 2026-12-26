use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RampStop {
    pub offset: f32,
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientRay {
    Line { from: [f32; 2], to: [f32; 2] },
    Ring { center: [f32; 2], radii: [f32; 2] },
    Turn { center: [f32; 2], from_degrees: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrawnGradient {
    Solid([f32; 4]),
    Ramp {
        ray: GradientRay,
        repeats: bool,
        stops: Vec<RampStop>,
    },
}

#[derive(Clone, Copy, Debug)]
struct Mark {
    at: f64,
    color: [f32; 4],
}

#[derive(Clone, Copy)]
struct Placed {
    at: f64,
    color: Option<Color>,
}

const FULL_TURN: f32 = 360.0;
const FAR: f64 = 1e6;
const LONG_AXIS: f32 = 1e6;
const SHORTEST_PERIOD: f64 = 1.0 / 64.0;
const STEPS_BETWEEN_COLORS: usize = 32;
const STEPS_BETWEEN_HUES: usize = 120;
const STEPS_IN_ALL: usize = 512;
const HARD_EDGE: f64 = 0.5;

impl Gradient {
    pub fn drawn(&self, em: f32, width: f32, height: f32) -> Option<DrawnGradient> {
        let (ray, extent) = self.ray(em, width, height);
        let placed = self.placed(em, extent)?;
        let marks = self.marks(&placed)?;
        let (first, last) = (*marks.first()?, *marks.last()?);
        let period = last.at - first.at;
        if self.repeating && period < SHORTEST_PERIOD {
            let marks = if period > 0.0 {
                marks
            } else {
                self.marks(&evenly_apart(&placed))?
            };
            return Some(DrawnGradient::Solid(average(&marks)));
        }
        let (ray, marks) = match ray {
            GradientRay::Line { from, to } => {
                let marks = if self.repeating {
                    marks
                } else {
                    softened(cut(&marks, -FAR, FAR))
                };
                let (start, end) = (marks[0].at, marks[marks.len() - 1].at);
                let along = |at: f64| {
                    let share = if extent > 0.0 {
                        (at / f64::from(extent)) as f32
                    } else {
                        0.0
                    };
                    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * share)
                };
                let ray = GradientRay::Line {
                    from: along(start),
                    to: along(end),
                };
                (ray, marks)
            },
            GradientRay::Ring { center, radii } => {
                let marks = if self.repeating {
                    from_the_center(&marks, period)
                } else if last.at <= 0.0 {
                    return Some(DrawnGradient::Solid(last.color));
                } else {
                    softened(cut(&marks, 0.0, FAR))
                };
                let reach = marks[marks.len() - 1].at as f32;
                let slope = radii[1] / radii[0].max(f32::MIN_POSITIVE);
                let ray = GradientRay::Ring {
                    center,
                    radii: [reach, (reach * slope).clamp(f32::MIN_POSITIVE, LONG_AXIS)],
                };
                (ray, marks)
            },
            GradientRay::Turn { .. } => {
                let turn = f64::from(FULL_TURN);
                let marks = if self.repeating {
                    let copies = ((0.0 - last.at) / period).ceil() as i64
                        ..=((turn - first.at) / period).floor() as i64;
                    let copied = copies.flat_map(|copy| {
                        marks.iter().map(move |mark| Mark {
                            at: mark.at + copy as f64 * period,
                            ..*mark
                        })
                    });
                    copied.collect()
                } else {
                    marks
                };
                (ray, cut(&marks, 0.0, turn))
            },
        };
        let start = match ray {
            GradientRay::Line { .. } => marks[0].at,
            _ => 0.0,
        };
        let span = match ray {
            GradientRay::Turn { .. } => f64::from(FULL_TURN),
            _ => marks[marks.len() - 1].at - start,
        };
        let mut stops: Vec<_> = marks
            .iter()
            .map(|mark| RampStop {
                offset: ((mark.at - start) / span).clamp(0.0, 1.0) as f32,
                color: mark.color,
            })
            .collect();
        if stops[0].offset > 0.0 {
            let color = stops[0].color;
            stops.insert(0, RampStop { offset: 0.0, color });
        }
        if let Some(&RampStop { offset, color }) = stops.last()
            && offset < 1.0
        {
            stops.push(RampStop { offset: 1.0, color });
        }
        Some(DrawnGradient::Ramp {
            ray,
            repeats: self.repeating && !matches!(ray, GradientRay::Turn { .. }),
            stops,
        })
    }

    fn ray(&self, em: f32, width: f32, height: f32) -> (GradientRay, f32) {
        match self.shape {
            GradientShape::Line(direction) => {
                let [x, y] = direction.unit(width, height);
                let extent = (width * x).abs() + (height * y).abs();
                let [middle_x, middle_y] = [width / 2.0, height / 2.0];
                let [half_x, half_y] = [x * extent / 2.0, y * extent / 2.0];
                let ray = GradientRay::Line {
                    from: [middle_x - half_x, middle_y - half_y],
                    to: [middle_x + half_x, middle_y + half_y],
                };
                (ray, extent)
            },
            GradientShape::Ring { ending, center } => {
                let (x, y) = center.used(em, width, height);
                let radii = ending.radii(em, [x, y], [width, height]);
                let center = [x, y];
                (GradientRay::Ring { center, radii }, radii[0])
            },
            GradientShape::Turn { from, center } => {
                let (x, y) = center.used(em, width, height);
                let ray = GradientRay::Turn {
                    center: [x, y],
                    from_degrees: from.value().rem_euclid(FULL_TURN),
                };
                (ray, FULL_TURN)
            },
        }
    }

    fn placed(&self, em: f32, extent: f32) -> Option<Vec<Placed>> {
        let mut places: Vec<(Option<f64>, Option<Color>)> = Vec::new();
        let along = |position: StopPosition| f64::from(position.along(em, extent));
        for stop in self.stops.iter() {
            match stop {
                GradientStop::Color { color, at } => {
                    let color = Some(to_absolute(color)?);
                    places.push((at[0].map(along), color));
                    places.extend(at[1].map(|second| (Some(along(second)), color)));
                },
                GradientStop::Hint(at) => places.push((Some(along(*at)), None)),
            }
        }
        places.first_mut()?.0.get_or_insert(0.0);
        let end = places.last_mut()?;
        end.0.get_or_insert(f64::from(extent));
        let mut furthest = f64::NEG_INFINITY;
        for at in places.iter_mut().filter_map(|(at, _)| at.as_mut()) {
            furthest = furthest.max(*at);
            *at = furthest;
        }
        let mut placed: Vec<Placed> = Vec::with_capacity(places.len());
        for (index, &(at, color)) in places.iter().enumerate() {
            let at = at.unwrap_or_else(|| {
                let before = placed[index - 1].at;
                let mut later = places[index..].iter().enumerate();
                let (ahead, after) = later
                    .find_map(|(ahead, (at, _))| Some((ahead, (*at)?)))
                    .unwrap_or((1, before));
                before + (after - before) / (ahead + 1) as f64
            });
            placed.push(Placed { at, color });
        }
        Some(placed)
    }

    fn marks(&self, placed: &[Placed]) -> Option<Vec<Mark>> {
        let method = self
            .interpolation
            .unwrap_or_else(|| ColorInterpolation::assumed(&self.stops));
        let most = match method.space {
            ColorSpace::Hsl | ColorSpace::Hwb | ColorSpace::Lch | ColorSpace::Oklch => {
                STEPS_BETWEEN_HUES
            },
            _ => STEPS_BETWEEN_COLORS,
        };
        let steps = (STEPS_IN_ALL / placed.len()).clamp(2, most);
        let mut marks = Vec::with_capacity(placed.len());
        let mut before: Option<(f64, Color)> = None;
        let mut hint = None;
        for place in placed {
            let Some(color) = place.color else {
                hint = Some(place.at);
                continue;
            };
            if let Some((from, start)) = before
                && place.at > from
            {
                let span = place.at - from;
                let bend = hint.take().map(|at| (at - from) / span);
                let plain =
                    method.space == ColorSpace::Srgb && start.is_legacy() && color.is_legacy();
                if !plain || bend.is_some_and(|bend| bend != 0.5) {
                    for step in 1..steps {
                        let share = step as f64 / steps as f64;
                        let (share, progress) = bend.map_or((share, share), |bend| {
                            let share = around(share, bend);
                            (share, bent(share, bend))
                        });
                        marks.push(Mark {
                            at: from + share * span,
                            color: mixed(method, start, color, progress)?,
                        });
                    }
                }
            }
            hint = None;
            marks.push(Mark {
                at: place.at,
                color: channels(color)?,
            });
            before = Some((place.at, color));
        }
        Some(marks)
    }
}

fn around(share: f64, bend: f64) -> f64 {
    if bend <= 0.0 || bend >= 1.0 {
        share
    } else if share < 0.5 {
        share * 2.0 * bend
    } else {
        bend + (share - 0.5) * 2.0 * (1.0 - bend)
    }
}

fn bent(share: f64, bend: f64) -> f64 {
    if bend <= 0.0 {
        1.0
    } else if bend >= 1.0 {
        0.0
    } else {
        share.powf(0.5f64.ln() / bend.ln())
    }
}

fn channels(color: Color) -> Option<[f32; 4]> {
    let (red, green, blue, alpha) = color.to_srgb()?;
    Some([red, green, blue, alpha].map(|channel| channel.clamp(0.0, 1.0)))
}

fn mixed(method: ColorInterpolation, from: Color, to: Color, progress: f64) -> Option<[f32; 4]> {
    let share = (progress * 100.0) as f32;
    channels(Color::mix(
        method.space,
        method.hue,
        from,
        Some(100.0 - share),
        to,
        Some(share),
    )?)
}

fn premultiplied(color: [f32; 4]) -> [f32; 4] {
    let [red, green, blue, alpha] = color;
    [red * alpha, green * alpha, blue * alpha, alpha]
}

fn straight(color: [f32; 4]) -> [f32; 4] {
    let [red, green, blue, alpha] = color;
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    [red / alpha, green / alpha, blue / alpha, alpha]
}

fn color_at(marks: &[Mark], at: f64) -> [f32; 4] {
    let after = marks.partition_point(|mark| mark.at <= at);
    let (Some(before), Some(next)) = (
        after.checked_sub(1).and_then(|before| marks.get(before)),
        marks.get(after),
    ) else {
        let end = if after == 0 { 0 } else { marks.len() - 1 };
        return marks[end].color;
    };
    let share = ((at - before.at) / (next.at - before.at)) as f32;
    let (from, to) = (premultiplied(before.color), premultiplied(next.color));
    straight([0, 1, 2, 3].map(|channel| from[channel] + (to[channel] - from[channel]) * share))
}

fn cut(marks: &[Mark], from: f64, to: f64) -> Vec<Mark> {
    let mut kept: Vec<_> = marks
        .iter()
        .copied()
        .filter(|mark| mark.at >= from && mark.at <= to)
        .collect();
    let edge = |at: f64| Mark {
        at,
        color: color_at(marks, at),
    };
    if marks[0].at < from && kept.first().is_none_or(|mark| mark.at > from) {
        kept.insert(0, edge(from));
    }
    if marks[marks.len() - 1].at > to && kept.last().is_none_or(|mark| mark.at < to) {
        kept.push(edge(to));
    }
    if kept.is_empty() {
        kept.push(edge(from));
    }
    kept
}

fn softened(mut marks: Vec<Mark>) -> Vec<Mark> {
    let (first, last) = (marks[0], marks[marks.len() - 1]);
    if last.at - first.at < SHORTEST_PERIOD {
        marks.insert(
            0,
            Mark {
                at: (first.at - HARD_EDGE).max(first.at.min(0.0)),
                ..first
            },
        );
        marks.push(Mark {
            at: last.at + HARD_EDGE,
            ..last
        });
    } else if marks[marks.len() - 2].at == last.at {
        marks.push(Mark {
            at: last.at + HARD_EDGE,
            ..last
        });
    }
    marks
}

fn from_the_center(marks: &[Mark], period: f64) -> Vec<Mark> {
    let first = marks[0].at;
    let split = (-first).rem_euclid(period) + first;
    let mut turned = vec![Mark {
        at: 0.0,
        color: color_at(marks, split),
    }];
    turned.extend(
        marks
            .iter()
            .filter(|mark| mark.at > split)
            .map(|mark| Mark {
                at: mark.at - split,
                ..*mark
            }),
    );
    turned.extend(
        marks
            .iter()
            .filter(|mark| mark.at <= split)
            .map(|mark| Mark {
                at: mark.at - split + period,
                ..*mark
            }),
    );
    let end = turned[0].color;
    if turned[turned.len() - 1].at < period {
        turned.push(Mark {
            at: period,
            color: end,
        });
    }
    turned
}

fn evenly_apart(placed: &[Placed]) -> Vec<Placed> {
    let gaps = placed.iter().filter(|place| place.color.is_some());
    gaps.enumerate()
        .map(|(index, place)| Placed {
            at: index as f64,
            ..*place
        })
        .collect()
}

fn average(marks: &[Mark]) -> [f32; 4] {
    let whole = marks[marks.len() - 1].at - marks[0].at;
    if whole <= 0.0 {
        return marks[0].color;
    }
    let mut sum = [0.0; 4];
    for pair in marks.windows(2) {
        let weight = ((pair[1].at - pair[0].at) / whole / 2.0) as f32;
        for color in [pair[0].color, pair[1].color].map(premultiplied) {
            for (sum, channel) in sum.iter_mut().zip(color) {
                *sum += channel * weight;
            }
        }
    }
    straight(sum)
}

impl LineDirection {
    fn unit(self, width: f32, height: f32) -> [f32; 2] {
        match self {
            Self::Angle(angle) => {
                let (sine, cosine) = angle.radians().sin_cos();
                [sine, -cosine]
            },
            Self::Toward { x, y: 0 } => [f32::from(x), 0.0],
            Self::Toward { x: 0, y } => [0.0, f32::from(y)],
            Self::Toward { x, y } => {
                let [x, y] = [f32::from(x) * height, f32::from(y) * width];
                let length = x.hypot(y);
                if length > 0.0 {
                    [x / length, y / length]
                } else {
                    [0.0, 1.0]
                }
            },
        }
    }
}

impl RingEnding {
    fn radii(self, em: f32, [x, y]: [f32; 2], [width, height]: [f32; 2]) -> [f32; 2] {
        let (circle, reach) = match self {
            Self::Circle(radius) => return [radius.to_px(em, 16.0, 0.0).max(0.0); 2],
            Self::Ellipse(across, along) => {
                return [
                    across.to_px(em, 16.0, width).max(0.0),
                    along.to_px(em, 16.0, height).max(0.0),
                ];
            },
            Self::Reach { circle, reach } => (circle, reach),
        };
        let far = matches!(reach, RingReach::FarthestSide | RingReach::FarthestCorner);
        let pick = |first: f32, second: f32| {
            if far {
                first.max(second)
            } else {
                first.min(second)
            }
        };
        let across = pick(x.abs(), (width - x).abs());
        let along = pick(y.abs(), (height - y).abs());
        let to_side = matches!(reach, RingReach::ClosestSide | RingReach::FarthestSide);
        match (circle, to_side) {
            (true, true) => [pick(across, along); 2],
            (false, true) => [across, along],
            (true, false) => [across.hypot(along); 2],
            (false, false) if across <= 0.0 || along <= 0.0 => [across, along],
            (false, false) => {
                let root = std::f32::consts::SQRT_2;
                [across * root, along * root]
            },
        }
    }
}
