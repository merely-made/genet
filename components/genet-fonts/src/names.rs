use parley::fontique::{Collection, SourceCache, SourceInfo};
use parley::{FontVariation, setting::Tag};
use skrifa::raw::FileRef;
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider};

pub(crate) fn face_index(file: &[u8], name: Option<&str>) -> Option<u32> {
    let mut fonts = FileRef::new(file).ok()?.fonts();
    let Some(name) = name else {
        return fonts.next()?.is_ok().then_some(0);
    };
    let position = fonts.position(|font| {
        font.is_ok_and(|font| string(&font, StringId::POSTSCRIPT_NAME).as_deref() == Some(name))
    })?;
    u32::try_from(position).ok()
}

pub(crate) fn instance_variations(file: &[u8], index: u32, name: &str) -> Vec<FontVariation> {
    let Ok(font) = FontRef::from_index(file, index) else {
        return Vec::new();
    };
    let instance = font
        .named_instances()
        .iter()
        .find(|instance| string(&font, instance.subfamily_name_id()).as_deref() == Some(name));
    let coordinates = instance.iter().flat_map(|instance| instance.user_coords());
    font.axes()
        .iter()
        .zip(coordinates)
        .map(|(axis, value)| FontVariation::new(Tag::new(&axis.tag().to_be_bytes()), value))
        .collect()
}

pub(crate) fn installed_face(
    collection: &mut Collection,
    cache: &mut SourceCache,
    name: &str,
) -> Option<(SourceInfo, u32)> {
    let wanted = name.to_lowercase();
    let start = squeezed(name);
    let mut families = collection
        .family_names()
        .filter(|family| start.starts_with(&squeezed(family)))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    families.sort_by_key(|family| std::cmp::Reverse(family.len()));
    families.iter().find_map(|family| {
        let family = collection.family_by_name(family)?;
        family.fonts().iter().find_map(|face| {
            let file = cache.get(face.source())?;
            let font = FontRef::from_index(file.as_ref(), face.index()).ok()?;
            [StringId::FULL_NAME, StringId::POSTSCRIPT_NAME]
                .into_iter()
                .filter_map(|id| string(&font, id))
                .any(|found| found.to_lowercase() == wanted)
                .then(|| (face.source().clone(), face.index()))
        })
    })
}

fn squeezed(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

fn string(font: &FontRef<'_>, id: StringId) -> Option<String> {
    Some(
        font.localized_strings(id)
            .english_or_first()?
            .chars()
            .collect(),
    )
}
