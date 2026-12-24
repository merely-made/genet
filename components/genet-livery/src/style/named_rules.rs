use std::sync::Arc;

use genet_fonts::file_url;
use livery::media::Device;
use livery::stylesheet::{Conditional, FaceSource, FontFaceRule, Keyframes};
use livery::values::{CounterStyleRule, CounterStyles};

use super::StyleSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct NamedRules {
    font_faces: Vec<Conditional<FontFaceRule>>,
    keyframes: Vec<Conditional<SourcedKeyframes>>,
    counter_styles: Vec<Conditional<CounterStyleRule>>,
    fixed_counter_styles: Option<Arc<CounterStyles>>,
}

#[derive(Clone, Debug, PartialEq)]
struct SourcedKeyframes {
    rule: Keyframes,
    source_url: Option<Arc<str>>,
}

impl NamedRules {
    pub(super) fn add_keyframes(
        &mut self,
        rules: &[Conditional<Keyframes>],
        source_url: Option<&str>,
    ) {
        let source_url = source_url.map(Arc::<str>::from);
        self.keyframes.extend(rules.iter().cloned().map(|rule| {
            rule.map(|rule| SourcedKeyframes {
                rule,
                source_url: source_url.clone(),
            })
        }));
    }

    pub(super) fn add_font_faces(
        &mut self,
        rules: impl IntoIterator<Item = Conditional<FontFaceRule>>,
    ) {
        self.font_faces.extend(rules);
    }

    pub(super) fn add_counter_styles(&mut self, rules: &[Conditional<CounterStyleRule>]) {
        self.counter_styles.extend_from_slice(rules);
    }

    pub(super) fn finish(mut self) -> Self {
        self.fixed_counter_styles = self
            .counter_styles
            .iter()
            .all(Conditional::is_unconditional)
            .then(|| CounterStyles::with_rules(self.counter_styles.iter().map(Conditional::rule)));
        self
    }
}

impl StyleSet {
    pub fn font_faces<'a>(&'a self, device: &'a Device) -> impl Iterator<Item = &'a FontFaceRule> {
        in_force(&self.named.font_faces, device)
    }

    pub fn names_font_file(&self, url: &str) -> bool {
        let file = file_url(url);
        self.named
            .font_faces
            .iter()
            .flat_map(|face| face.rule().sources())
            .filter_map(FaceSource::url)
            .any(|named| file_url(named) == file)
    }

    pub fn counter_styles(&self, device: &Device) -> Arc<CounterStyles> {
        self.named.fixed_counter_styles.clone().unwrap_or_else(|| {
            CounterStyles::with_rules(in_force(&self.named.counter_styles, device))
        })
    }

    pub(crate) fn keyframes(
        &self,
        name: &str,
        device: &Device,
    ) -> Option<(&Keyframes, Option<&str>)> {
        self.named
            .keyframes
            .iter()
            .rev()
            .find(|entry| entry.rule().rule.name() == name && entry.applies(device))
            .map(Conditional::rule)
            .map(|entry| (&entry.rule, entry.source_url.as_deref()))
    }
}

fn in_force<'a, T>(rules: &'a [Conditional<T>], device: &'a Device) -> impl Iterator<Item = &'a T> {
    rules
        .iter()
        .filter(|rule| rule.applies(device))
        .map(Conditional::rule)
}

#[derive(Clone, Debug, Default)]
pub struct ActiveFontFaces {
    rules: Vec<FontFaceRule>,
    followed: Option<(u64, Device)>,
}

impl ActiveFontFaces {
    pub fn follow(&mut self, styles: &StyleSet, device: &Device) -> bool {
        let current = Some((styles.generation(), *device));
        if self.followed == current {
            return false;
        }
        self.followed = current;
        if styles.font_faces(device).eq(&self.rules) {
            return false;
        }
        self.rules = styles.font_faces(device).cloned().collect();
        true
    }

    pub fn rules(&self) -> &[FontFaceRule] {
        &self.rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "
        @font-face { font-family: Always; src: url(a.ttf) }
        @media (min-width: 500px) {
            @font-face { font-family: Wide; src: url(b.ttf) }
            @keyframes move { from { left: 1px } }
            @counter-style stars { system: cyclic; symbols: '*'; suffix: '' }
        }
        @keyframes Move { from { left: 2px } }";

    fn families(faces: &ActiveFontFaces) -> Vec<&str> {
        faces.rules().iter().map(FontFaceRule::family).collect()
    }

    #[test]
    fn rules_that_define_a_name_follow_their_media_conditions() {
        let styles = StyleSet::parse("", &[SHEET]);
        let (narrow, wide) = (Device::screen(400.0, 300.0), Device::screen(600.0, 300.0));
        let style = "stars".parse().expect("a counter style name");
        let marker = |device| styles.counter_styles(device).marker(&style, 3);
        assert_eq!(marker(&wide).as_deref(), Some("*"));
        assert_ne!(marker(&narrow).as_deref(), Some("*"));
        assert!(styles.keyframes("move", &wide).is_some());
        assert!(styles.keyframes("move", &narrow).is_none());
        assert!(styles.keyframes("Move", &narrow).is_some());

        let mut faces = ActiveFontFaces::default();
        assert!(faces.follow(&styles, &narrow));
        assert_eq!(families(&faces), ["Always"]);
        assert!(!faces.follow(&styles, &narrow));
        assert!(!faces.follow(&styles, &Device::screen(450.0, 300.0)));
        assert!(faces.follow(&styles, &wide));
        assert_eq!(families(&faces), ["Always", "Wide"]);
    }

    #[test]
    fn a_sheet_condition_covers_its_named_rules() {
        let screen = Device::screen(400.0, 300.0);
        for (media, count) in [("print", 0), ("screen", 1), ("(min-width: 500px)", 0)] {
            let sheet = genet_document_resources::ResolvedStylesheet {
                sheet_id: 1,
                owner: genet_document_resources::StylesheetOwner::Linked,
                owner_node: None,
                source_url: Some("https://example.test/a/site.css".to_owned()),
                requested_url: None,
                content_type: None,
                media: Some(media.to_owned()),
                imports: Vec::new(),
                import_parent: None,
                text: "@font-face { font-family: F; src: url(f.ttf) }".to_owned(),
                document_order: 0,
            };
            let styles = StyleSet::parse_resolved("", &[sheet]);
            assert_eq!(styles.font_faces(&screen).count(), count, "{media}");
        }
    }
}
