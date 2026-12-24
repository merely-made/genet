use crate::names::{face_index, instance_variations};
use crate::{FontSet, GenericFontError, unpacked_font};
use parley::fontique::{
    AwaitedSource, Blob, FaceDeclaration, FontInfo, SourceId, SourceInfo, SourceKind,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FaceSource<'a> {
    Local(&'a str),
    Url(&'a str),
}

#[derive(Clone, Debug)]
pub struct FaceRequest<'a> {
    pub family: &'a str,
    pub sources: Vec<FaceSource<'a>>,
    pub named_instance: Option<&'a str>,
    pub declaration: FaceDeclaration,
}

#[derive(Clone, Debug)]
struct HeldFont {
    file: Arc<Vec<u8>>,
    font: Arc<OnceLock<Option<SourceInfo>>>,
}

impl PartialEq for HeldFont {
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file
    }
}

impl HeldFont {
    fn new(file: Vec<u8>) -> Self {
        Self {
            file: Arc::new(file),
            font: Arc::default(),
        }
    }

    fn font(&self) -> Option<(&SourceInfo, &Blob<u8>)> {
        let source = self
            .font
            .get_or_init(|| {
                let font = unpacked_font(&self.file)?;
                Some(SourceInfo::new(
                    SourceId::new(),
                    SourceKind::Memory(Blob::new(font)),
                ))
            })
            .as_ref()?;
        match source.kind() {
            SourceKind::Memory(font) => Some((source, font)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontLedger {
    sources: BTreeMap<String, HeldFont>,
    installed: BTreeMap<String, HeldFont>,
    missing: BTreeSet<String>,
    generics: BTreeMap<String, Vec<u8>>,
    on_demand: bool,
}

impl FontLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_demand() -> Self {
        Self {
            on_demand: true,
            ..Self::default()
        }
    }

    pub fn source(&self, url: &str) -> Option<&[u8]> {
        self.sources
            .get(file_url(url))
            .map(|held| held.file.as_slice())
    }

    pub fn set_source(&mut self, url: String, file: Vec<u8>) -> bool {
        let url = file_url(&url);
        if self.sources.get(url).is_some_and(|held| *held.file == file) {
            return false;
        }
        self.missing.remove(url);
        self.sources.insert(url.to_owned(), HeldFont::new(file));
        true
    }

    pub fn set_missing(&mut self, url: &str) -> bool {
        let url = file_url(url);
        self.sources.remove(url).is_some() | self.missing.insert(url.to_owned())
    }

    pub fn replace_sources(
        &mut self,
        sources: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> bool {
        let were_missing = !std::mem::take(&mut self.missing).is_empty();
        replace(&mut self.sources, sources) | were_missing
    }

    pub fn retain_sources(&mut self, named: impl Fn(&str) -> bool) {
        self.sources.retain(|url, _| named(url));
        self.missing.retain(|url| named(url));
    }

    pub fn install(&mut self, address: String, file: Vec<u8>) -> bool {
        if self
            .installed
            .get(&address)
            .is_some_and(|held| *held.file == file)
        {
            return false;
        }
        self.installed.insert(address, HeldFont::new(file));
        true
    }

    pub fn replace_installed(
        &mut self,
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> bool {
        replace(&mut self.installed, files)
    }

    pub fn replace_generics(
        &mut self,
        generics: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<bool, GenericFontError> {
        let next: BTreeMap<_, _> = generics.into_iter().collect();
        if self.generics == next {
            return Ok(false);
        }
        let mut validation = FontSet::without_system_fonts();
        for (generic, bytes) in &next {
            validation.register_generic(bytes.clone(), generic)?;
        }
        self.generics = next;
        Ok(true)
    }

    pub fn build<'a>(
        &self,
        base: FontSet,
        faces: impl IntoIterator<Item = FaceRequest<'a>>,
    ) -> FontSet {
        let mut fonts = base;
        for (_, font) in self.installed.values().filter_map(HeldFont::font) {
            fonts.install(font.clone());
        }
        for (generic, bytes) in &self.generics {
            let _ = fonts.register_generic(bytes.clone(), generic);
        }
        let mut families = BTreeMap::<String, (&str, Vec<FontInfo>)>::new();
        let mut awaited = Vec::new();
        for face in faces {
            let font = self.resolve(&mut fonts, &face, &mut awaited);
            families
                .entry(face.family.to_lowercase())
                .or_insert_with(|| (face.family, Vec::new()))
                .1
                .extend(font);
        }
        fonts.declare(families.into_values(), awaited);
        fonts
    }

    fn resolve(
        &self,
        fonts: &mut FontSet,
        face: &FaceRequest<'_>,
        awaited: &mut Vec<(String, AwaitedSource)>,
    ) -> Option<FontInfo> {
        face.sources.iter().find_map(|source| match *source {
            FaceSource::Local(name) => {
                let (source, index) = fonts.installed_face(name)?;
                let declaration = match face.named_instance {
                    Some(_) => {
                        let file = fonts.context_mut().source_cache.get(&source)?;
                        declaration(face, file.as_ref(), index)
                    },
                    None => face.declaration.clone(),
                };
                FontInfo::declared(source, index, Arc::new(declaration))
            },
            FaceSource::Url(url) => {
                let file = file_url(url);
                if let Some(held) = self.sources.get(file) {
                    let (source, font) = held.font()?;
                    let name = url[file.len()..].strip_prefix('#');
                    let index = face_index(font.as_ref(), name.filter(|name| !name.is_empty()))?;
                    let declaration = declaration(face, font.as_ref(), index);
                    return FontInfo::declared(source.clone(), index, Arc::new(declaration));
                }
                if !self.on_demand || self.missing.contains(file) {
                    return None;
                }
                let source = AwaitedSource::default();
                awaited.push((file.to_owned(), source.clone()));
                Some(FontInfo::awaited(
                    source,
                    Arc::new(face.declaration.clone()),
                ))
            },
        })
    }
}

fn declaration(face: &FaceRequest<'_>, file: &[u8], index: u32) -> FaceDeclaration {
    let mut declaration = face.declaration.clone();
    if let Some(name) = face.named_instance {
        let mut variations = instance_variations(file, index, name);
        variations.extend_from_slice(&declaration.variations);
        declaration.variations = variations.into();
    }
    declaration
}

fn replace(
    held: &mut BTreeMap<String, HeldFont>,
    files: impl IntoIterator<Item = (String, Vec<u8>)>,
) -> bool {
    let mut before = std::mem::take(held);
    let mut changed = false;
    for (url, file) in files {
        let url = file_url(&url);
        let same = before.remove(url).filter(|held| *held.file == file);
        changed |= same.is_none();
        let next = same.unwrap_or_else(|| HeldFont::new(file));
        held.insert(url.to_owned(), next);
    }
    changed || !before.is_empty()
}

pub fn file_url(url: &str) -> &str {
    url.split_once('#').map_or(url, |(file, _)| file)
}
