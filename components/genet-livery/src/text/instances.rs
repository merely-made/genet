use std::collections::BTreeMap;

use kurbo::Affine;

use super::{shaped::FontRun, *};
use crate::paint::affine;

/// The values an instance of a variable font is drawn with, by axis.
pub(super) type Axes = Vec<([u8; 4], f32)>;

/// Files and their instances, each under one name.
#[derive(Debug, Default)]
pub(super) struct FontInstances {
    files: HashMap<(u64, u32), (u64, Arc<Vec<u8>>)>,
    keys: HashMap<(u64, u32, Vec<([u8; 4], u32)>), FontInstanceKey>,
}

/// What the renderer has to make up because no face of the family has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MadeUp {
    /// How far the top of a letter leans to the right, for each pixel above the baseline.
    lean: f32,
    is_bold: bool,
}

impl MadeUp {
    pub(super) fn of(synthesis: parley::fontique::Synthesis) -> Self {
        Self {
            lean: synthesis
                .skew()
                .map_or(0.0, |degrees| degrees.to_radians().tan()),
            is_bold: synthesis.embolden(),
        }
    }

    /// How the letters of a run lean, and how much wider they are to the right.
    pub(super) fn reach(self, run: &TextRunItem) -> (Affine, f32) {
        let lean = self.leaning(run);
        let thicker = if self.is_bold {
            stroke_gain(run.font_size)
        } else {
            0.0
        };
        (lean.map_or(Affine::IDENTITY, |lean| affine(&lean)), thicker)
    }

    fn leaning(self, run: &TextRunItem) -> Option<TransformSpec> {
        let mut baselines = run.glyphs.iter().map(|glyph| glyph.point.y);
        let baseline = baselines.next().unwrap_or_default();
        let leans = self.lean != 0.0 && baselines.all(|other| other == baseline);
        leans.then(|| TransformSpec {
            origin: LayoutPoint::new(0.0, 0.0),
            transform: LayoutTransform {
                m21: -self.lean,
                m41: self.lean * baseline,
                ..LayoutTransform::identity()
            },
            kind: TransformKind::Standard,
        })
    }

    pub(super) fn draw(self, run: TextRunItem, commands: &mut Vec<PaintCmd>) {
        let lean = self.leaning(&run);
        let leans = lean.is_some();
        commands.extend(lean.map(PaintCmd::PushTransform));
        if self.is_bold {
            let mut again = run.clone();
            let thicker = stroke_gain(run.font_size);
            for glyph in &mut again.glyphs {
                glyph.point.x += thicker;
            }
            commands.push(PaintCmd::DrawText(again));
        }
        commands.push(PaintCmd::DrawText(run));
        if leans {
            commands.push(PaintCmd::PopTransform);
        }
    }
}

/// How much wider a made up bold stroke is, about what a bold face adds.
fn stroke_gain(size: f32) -> f32 {
    size / 32.0 + 0.25
}

fn hash_on(hash: u64, bytes: impl IntoIterator<Item = u8>) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.into_iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

fn named(hash: u64) -> FontInstanceKey {
    FontInstanceKey::new(IdNamespace((hash >> 32) as u32), hash as u32)
}

pub(super) fn axes(variations: &[parley::FontVariation]) -> Axes {
    let by_tag = variations
        .iter()
        .map(|axis| (axis.tag.to_bytes(), axis.value))
        .collect::<BTreeMap<_, _>>();
    by_tag.into_iter().collect()
}

impl TextSystem {
    pub(super) fn intern_font(&mut self, run: &FontRun) -> FontInstanceKey {
        let FontRun { font, axes, .. } = run;
        let bits = axes.iter().map(|(tag, value)| (*tag, value.to_bits()));
        let identity = (font.data.id(), font.index, bits.collect::<Vec<_>>());
        if let Some(key) = self.font_instances.keys.get(&identity) {
            return *key;
        }
        let (hash, data) = (self.font_instances.files)
            .entry((font.data.id(), font.index))
            .or_insert_with(|| {
                let bytes = font.data.data();
                let content = bytes.iter().copied().chain(font.index.to_le_bytes());
                let hash = hash_on(0xcbf2_9ce4_8422_2325, content);
                (hash, Arc::new(bytes.to_vec()))
            });
        let on_axes = (identity.2.iter())
            .flat_map(|(tag, value)| tag.iter().copied().chain(value.to_le_bytes()));
        let key = named(hash_on(*hash, on_axes));
        self.letters.learn(key, font, axes);
        self.fonts.entry(key).or_insert_with(|| FontResource {
            key,
            data: Arc::clone(data),
            index: font.index,
            axes: axes.clone(),
        });
        self.font_instances.keys.insert(identity, key);
        key
    }
}
