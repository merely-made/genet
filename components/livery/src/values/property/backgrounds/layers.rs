use super::*;
use crate::values::GradientColor;
use crate::values::read::take;

const EXPECTED: ParseError = ParseError::expected("a list of backgrounds");

#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundParts<C = ComputedColor> {
    pub color: C,
    pub images: CommaList<Image<C>>,
    pub places: BackgroundPositions,
    pub sizes: CommaList<BackgroundSize>,
    pub repeats: CommaList<BackgroundRepeat>,
    pub attachments: CommaList<BackgroundAttachment>,
    pub origins: CommaList<BackgroundBox>,
    pub clips: CommaList<BackgroundClip>,
}

struct Layer<C> {
    color: Option<C>,
    image: Image<C>,
    place: (PositionX, PositionY),
    size: BackgroundSize,
    repeat: BackgroundRepeat,
    attachment: BackgroundAttachment,
    origin: BackgroundBox,
    clip: BackgroundClip,
}

fn read_place_and_size(
    parser: &mut Parser<'_>,
) -> Option<((PositionX, PositionY), BackgroundSize)> {
    let place = read_place(parser)?;
    let has_size = parser.try_parse(|parser| parser.expect_delim('/')).is_ok();
    let size = if has_size {
        BackgroundSize::read(parser)?
    } else {
        BackgroundSize::AUTO
    };
    Some((place, size))
}

impl<C: GradientColor> Layer<C> {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let (mut color, mut image, mut place, mut repeat, mut attachment) =
            (None, None, None, None, None);
        let (mut origin, mut second, mut area) = (None, None, None);
        while !parser.is_exhausted() {
            let taken = take(&mut image, parser, Image::read_layer)
                || take(&mut place, parser, read_place_and_size)
                || take(&mut repeat, parser, BackgroundRepeat::read)
                || take(&mut attachment, parser, keyword)
                || take(&mut origin, parser, keyword)
                || take(&mut area, parser, BackgroundClip::read_area)
                || (area.is_none() && take(&mut second, parser, keyword))
                || take(&mut color, parser, value);
            taken.then_some(())?;
        }
        let clip = match (area, second) {
            (Some(_), Some(_)) => return None,
            (Some(area), None) => area,
            (None, second) => second
                .or(origin)
                .map_or(BackgroundClip::BORDER_BOX, BackgroundClip::Box),
        };
        let unsaid = if area.is_some() {
            BackgroundBox::BorderBox
        } else {
            BackgroundBox::PaddingBox
        };
        let (place, size) =
            place.unwrap_or(((PositionX::START, PositionY::START), BackgroundSize::AUTO));
        Some(Self {
            color,
            image: image.unwrap_or(Image::None),
            place,
            size,
            repeat: repeat.unwrap_or(BackgroundRepeat::REPEAT),
            attachment: attachment.unwrap_or(BackgroundAttachment::Scroll),
            origin: origin.unwrap_or(unsaid),
            clip,
        })
    }

    fn write(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.image.is_none() {
            parts.push(self.image.to_string());
        }
        let sized = self.size != BackgroundSize::AUTO;
        if sized || self.place != (PositionX::START, PositionY::START) {
            parts.push(write_place(self.place.0, self.place.1)?);
        }
        if sized {
            parts.push(format!("/ {}", self.size));
        }
        if self.repeat != BackgroundRepeat::REPEAT {
            parts.push(self.repeat.to_string());
        }
        if self.attachment != BackgroundAttachment::Scroll {
            parts.push(self.attachment.to_string());
        }
        match (self.origin, self.clip) {
            (BackgroundBox::PaddingBox, BackgroundClip::BORDER_BOX) => {},
            (origin, BackgroundClip::Box(clip)) if origin == clip => parts.push(clip.to_string()),
            (origin, clip @ BackgroundClip::Box(_)) => parts.push(format!("{origin} {clip}")),
            (BackgroundBox::BorderBox, area) => parts.push(area.to_string()),
            (origin, area) => parts.push(format!("{origin} {area}")),
        }
        parts.extend(
            self.color
                .as_ref()
                .map(C::to_string)
                .filter(|color| color != "transparent"),
        );
        Some(if parts.is_empty() {
            "none".to_owned()
        } else {
            parts.join(" ")
        })
    }
}

impl<C: GradientColor> FromStr for BackgroundParts<C> {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let mut layers = split_top_level_commas(input)
            .into_iter()
            .map(|layer| {
                whole(layer, |parser| {
                    (!parser.is_exhausted()).then_some(())?;
                    Layer::read(parser)
                })
            })
            .collect::<Option<Vec<Layer<C>>>>()
            .ok_or(EXPECTED)?;
        let color = layers.last_mut().and_then(|layer| layer.color.take());
        if layers.iter().any(|layer| layer.color.is_some()) {
            return Err(EXPECTED);
        }
        fn list<C, T>(
            layers: &[Layer<C>],
            part: impl Fn(&Layer<C>) -> T,
        ) -> Result<CommaList<T>, ParseError> {
            CommaList::of(layers.iter().map(part).collect()).ok_or(EXPECTED)
        }
        Ok(Self {
            color: color.map_or_else(|| "transparent".parse(), Ok)?,
            images: list(&layers, |layer| layer.image.clone())?,
            places: BackgroundPositions {
                x: list(&layers, |layer| layer.place.0)?,
                y: list(&layers, |layer| layer.place.1)?,
            },
            sizes: list(&layers, |layer| layer.size)?,
            repeats: list(&layers, |layer| layer.repeat)?,
            attachments: list(&layers, |layer| layer.attachment)?,
            origins: list(&layers, |layer| layer.origin)?,
            clips: list(&layers, |layer| layer.clip)?,
        })
    }
}

impl<C: GradientColor> BackgroundParts<C> {
    pub fn read_longhands(texts: &[String]) -> Option<Self> {
        let [
            color,
            images,
            x,
            y,
            sizes,
            repeats,
            attachments,
            origins,
            clips,
        ] = texts
        else {
            return None;
        };
        Some(Self {
            color: color.parse().ok()?,
            images: images.parse().ok()?,
            places: BackgroundPositions {
                x: x.parse().ok()?,
                y: y.parse().ok()?,
            },
            sizes: sizes.parse().ok()?,
            repeats: repeats.parse().ok()?,
            attachments: attachments.parse().ok()?,
            origins: origins.parse().ok()?,
            clips: clips.parse().ok()?,
        })
    }

    pub fn longhand_texts(&self) -> [String; 9] {
        [
            self.color.to_string(),
            self.images.to_string(),
            self.places.x.to_string(),
            self.places.y.to_string(),
            self.sizes.to_string(),
            self.repeats.to_string(),
            self.attachments.to_string(),
            self.origins.to_string(),
            self.clips.to_string(),
        ]
    }

    pub fn serialize(&self) -> Option<String> {
        let count = self.images.items().len();
        let lengths = [
            self.places.x.items().len(),
            self.places.y.items().len(),
            self.sizes.items().len(),
            self.repeats.items().len(),
            self.attachments.items().len(),
            self.origins.items().len(),
            self.clips.items().len(),
        ];
        lengths
            .iter()
            .all(|length| *length == count)
            .then_some(())?;
        let layers = (0..count).map(|index| {
            Layer {
                color: (index + 1 == count).then(|| self.color.clone()),
                image: self.images.cycled(index).clone(),
                place: (*self.places.x.cycled(index), *self.places.y.cycled(index)),
                size: *self.sizes.cycled(index),
                repeat: *self.repeats.cycled(index),
                attachment: *self.attachments.cycled(index),
                origin: *self.origins.cycled(index),
                clip: *self.clips.cycled(index),
            }
            .write()
        });
        layers
            .collect::<Option<Vec<_>>>()
            .map(|layers| layers.join(", "))
    }
}
