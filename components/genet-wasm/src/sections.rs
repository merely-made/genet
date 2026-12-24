use std::ops::Range;

pub const FUNC_KIND: u8 = 0;
pub const TABLE_KIND: u8 = 1;
pub const MEMORY_KIND: u8 = 2;
pub const GLOBAL_KIND: u8 = 3;
pub const TAG_KIND: u8 = 4;

const CUSTOM: u8 = 0;
const IMPORT: u8 = 2;
const EXPORT: u8 = 7;
const START: u8 = 8;
const DATA_COUNT: u8 = 12;

struct Section {
    id: u8,
    whole: Range<usize>,
    payload: Range<usize>,
}

#[derive(Default)]
pub struct Sections {
    list: Vec<Section>,
    pub imports: Vec<(String, String, u8)>,
    pub exports: Vec<(String, u8, u32)>,
    pub start: Option<u32>,
}

fn leb_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let mut result: u64 = 0;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return u32::try_from(result).ok();
        }
    }
    None
}

fn skip_leb(bytes: &[u8], at: &mut usize) -> Option<()> {
    loop {
        let byte = *bytes.get(*at)?;
        *at += 1;
        if byte & 0x80 == 0 {
            return Some(());
        }
    }
}

fn skip_type(bytes: &[u8], at: &mut usize) -> Option<()> {
    let byte = *bytes.get(*at)?;
    *at += 1;
    if byte == 0x63 || byte == 0x64 {
        skip_leb(bytes, at)?;
    }
    Some(())
}

fn skip_limits(bytes: &[u8], at: &mut usize) -> Option<()> {
    let flags = *bytes.get(*at)?;
    *at += 1;
    skip_leb(bytes, at)?;
    if flags & 0x01 != 0 {
        skip_leb(bytes, at)?;
    }
    if flags & 0x08 != 0 {
        skip_leb(bytes, at)?;
    }
    Some(())
}

fn name(bytes: &[u8], at: &mut usize) -> Option<String> {
    let len = leb_u32(bytes, at)? as usize;
    let name = bytes.get(*at..at.checked_add(len)?)?;
    *at += len;
    String::from_utf8(name.to_vec()).ok()
}

fn read_imports(payload: &[u8]) -> Option<Vec<(String, String, u8)>> {
    let mut at = 0;
    let count = leb_u32(payload, &mut at)?;
    let mut out = Vec::new();
    for _ in 0..count {
        let module = name(payload, &mut at)?;
        let field = name(payload, &mut at)?;
        let kind = *payload.get(at)?;
        at += 1;
        match kind {
            FUNC_KIND => skip_leb(payload, &mut at)?,
            TABLE_KIND => {
                skip_type(payload, &mut at)?;
                skip_limits(payload, &mut at)?;
            },
            MEMORY_KIND => skip_limits(payload, &mut at)?,
            GLOBAL_KIND => {
                skip_type(payload, &mut at)?;
                at += 1;
            },
            TAG_KIND => {
                at += 1;
                skip_leb(payload, &mut at)?;
            },
            _ => return None,
        }
        out.push((module, field, kind));
    }
    (at == payload.len()).then_some(out)
}

fn read_exports(payload: &[u8]) -> Option<Vec<(String, u8, u32)>> {
    let mut at = 0;
    let count = leb_u32(payload, &mut at)?;
    let mut out = Vec::new();
    for _ in 0..count {
        let name = name(payload, &mut at)?;
        let kind = *payload.get(at)?;
        at += 1;
        out.push((name, kind, leb_u32(payload, &mut at)?));
    }
    (at == payload.len()).then_some(out)
}

fn put_leb(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn export_section(entries: &[(String, u8, u32)]) -> Vec<u8> {
    let mut payload = Vec::new();
    put_leb(&mut payload, entries.len() as u32);
    for (name, kind, index) in entries {
        put_leb(&mut payload, name.len() as u32);
        payload.extend_from_slice(name.as_bytes());
        payload.push(*kind);
        put_leb(&mut payload, *index);
    }
    let mut section = vec![EXPORT];
    put_leb(&mut section, payload.len() as u32);
    section.extend(payload);
    section
}

impl Sections {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
            return None;
        }
        let mut out = Self::default();
        let mut at = 8;
        while at < bytes.len() {
            let start = at;
            let id = bytes[at];
            at += 1;
            let size = leb_u32(bytes, &mut at)? as usize;
            let end = at.checked_add(size).filter(|end| *end <= bytes.len())?;
            let payload = &bytes[at..end];
            match id {
                IMPORT => out.imports = read_imports(payload)?,
                EXPORT => out.exports = read_exports(payload)?,
                START => out.start = Some(leb_u32(payload, &mut 0)?),
                _ => {},
            }
            out.list.push(Section {
                id,
                whole: start..end,
                payload: at..end,
            });
            at = end;
        }
        Some(out)
    }

    pub fn custom<'a>(&self, bytes: &'a [u8], wanted: &str, nth: usize) -> Option<&'a [u8]> {
        self.list
            .iter()
            .filter(|section| section.id == CUSTOM)
            .filter_map(|section| {
                let payload = &bytes[section.payload.clone()];
                let mut at = 0;
                (name(payload, &mut at)? == wanted).then(|| &payload[at..])
            })
            .nth(nth)
    }

    pub fn rewrite(
        &self,
        bytes: &[u8],
        extra: impl IntoIterator<Item = (String, u32)>,
        keep_start: bool,
    ) -> Vec<u8> {
        let mut entries = self.exports.clone();
        entries.extend(extra.into_iter().map(|(name, i)| (name, FUNC_KIND, i)));
        let mut exports = Some(export_section(&entries));
        let mut out = bytes[..8].to_vec();
        for section in &self.list {
            if section.id == EXPORT {
                out.extend(exports.take().unwrap_or_default());
                continue;
            }
            if (START..=DATA_COUNT).contains(&section.id) {
                out.extend(exports.take().unwrap_or_default());
            }
            if section.id != START || keep_start {
                out.extend_from_slice(&bytes[section.whole.clone()]);
            }
        }
        out.extend(exports.take().unwrap_or_default());
        out
    }
}
