use crate::FontSet;
use parley::fontique::{Attributes, LineMetrics, QueryFamily, QueryFont, QueryStatus};
use parley::{FontFamily, FontFamilyName, FontVariation};
use skrifa::instance::Size;
use skrifa::{FontRef, MetadataProvider, Tag};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
    pub x_height: Option<f32>,
    pub cap_height: Option<f32>,
    pub underline_thickness: Option<f32>,
    pub underline_depth: Option<f32>,
}

impl FontSet {
    pub fn first_available(
        &mut self,
        family: &FontFamily<'_>,
        attributes: Attributes,
        size: f32,
        variations: &[FontVariation],
    ) -> Option<FontMetrics> {
        let context = self.context_mut();
        let mut query = context.collection.query(&mut context.source_cache);
        let names = match family {
            FontFamily::Source(list) => FontFamilyName::parse_css_list(list)
                .map_while(Result::ok)
                .collect(),
            FontFamily::Single(name) => vec![name.clone()],
            FontFamily::List(names) => names.to_vec(),
        };
        query.set_families(names.iter().map(|name| match name {
            FontFamilyName::Named(name) => QueryFamily::Named(name),
            FontFamilyName::Generic(generic) => QueryFamily::Generic(*generic),
        }));
        query.set_attributes(attributes);
        let mut metrics = None;
        query.matches_primary_with(|font| {
            if font.covers(' ') {
                metrics = measured(font, size, variations);
            }
            if metrics.is_some() {
                QueryStatus::Stop
            } else {
                QueryStatus::Continue
            }
        });
        query.want_awaited(std::iter::once(' '));
        metrics
    }
}

fn measured(font: &QueryFont, size: f32, variations: &[FontVariation]) -> Option<FontMetrics> {
    let reference = FontRef::from_index(font.blob.as_ref(), font.index).ok()?;
    let given = variations
        .iter()
        .map(|setting| (Tag::new(&setting.tag.to_bytes()), setting.value));
    let location = reference
        .axes()
        .location(font.variation_settings().chain(given));
    let declaration = font.declaration.as_deref();
    let size = declaration.map_or(size, |face| face.used_size(size));
    let metrics = reference.metrics(Size::new(size), &location);
    let mut line = LineMetrics {
        ascent: metrics.ascent,
        descent: metrics.descent,
        leading: metrics.leading,
    };
    if let Some(face) = declaration {
        line = face.line_metrics(size, line);
    }
    Some(FontMetrics {
        ascent: line.ascent,
        descent: -line.descent,
        line_gap: line.leading,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
        underline_thickness: metrics.underline.map(|line| line.thickness),
        underline_depth: metrics.underline.map(|line| -line.offset),
    })
}
