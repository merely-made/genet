pub const START_EXPORT: &str = "\0genet-start";

const IMPORT_SECTION: u8 = 2;
const EXPORT_SECTION: u8 = 7;
const START_SECTION: u8 = 8;
pub const FUNC_KIND: u8 = 0;
pub const TABLE_KIND: u8 = 1;
pub const MEMORY_KIND: u8 = 2;
pub const GLOBAL_KIND: u8 = 3;

pub struct Prepared {
    pub bytes: Vec<u8>,
    pub has_start: bool,
    pub exports: Vec<(String, u8, u32)>,
    pub imports: Vec<(String, String, u8)>,
}

struct Section {
    id: u8,
    whole: std::ops::Range<usize>,
    payload: std::ops::Range<usize>,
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

fn skip_ref_or_val_type(bytes: &[u8], at: &mut usize) -> Option<()> {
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
            0 => skip_leb(payload, &mut at)?,
            1 => {
                skip_ref_or_val_type(payload, &mut at)?;
                skip_limits(payload, &mut at)?;
            },
            2 => skip_limits(payload, &mut at)?,
            3 => {
                skip_ref_or_val_type(payload, &mut at)?;
                at += 1;
            },
            4 => {
                at += 1;
                skip_leb(payload, &mut at)?;
            },
            _ => return None,
        }
        out.push((module, field, kind));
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

fn sections(bytes: &[u8]) -> Option<Vec<Section>> {
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
        return None;
    }
    let mut at = 8;
    let mut out = Vec::new();
    while at < bytes.len() {
        let start = at;
        let id = bytes[at];
        at += 1;
        let size = leb_u32(bytes, &mut at)? as usize;
        let end = at.checked_add(size).filter(|end| *end <= bytes.len())?;
        out.push(Section {
            id,
            whole: start..end,
            payload: at..end,
        });
        at = end;
    }
    Some(out)
}

fn read_exports(payload: &[u8]) -> Option<Vec<(String, u8, u32)>> {
    let mut at = 0;
    let count = leb_u32(payload, &mut at)?;
    let mut out = Vec::new();
    for _ in 0..count {
        let len = leb_u32(payload, &mut at)? as usize;
        let name = payload.get(at..at.checked_add(len)?)?;
        at += len;
        let kind = *payload.get(at)?;
        at += 1;
        let index = leb_u32(payload, &mut at)?;
        out.push((String::from_utf8(name.to_vec()).ok()?, kind, index));
    }
    (at == payload.len()).then_some(out)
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
    let mut section = vec![EXPORT_SECTION];
    put_leb(&mut section, payload.len() as u32);
    section.extend(payload);
    section
}

pub fn prepare(bytes: Vec<u8>) -> Prepared {
    let untouched = |bytes| Prepared {
        bytes,
        has_start: false,
        exports: Vec::new(),
        imports: Vec::new(),
    };
    let Some(list) = sections(&bytes) else {
        return untouched(bytes);
    };
    let imports = list
        .iter()
        .find(|s| s.id == IMPORT_SECTION)
        .and_then(|s| read_imports(&bytes[s.payload.clone()]))
        .unwrap_or_default();
    let export = list.iter().find(|s| s.id == EXPORT_SECTION);
    let mut entries = match export {
        Some(s) => match read_exports(&bytes[s.payload.clone()]) {
            Some(entries) => entries,
            None => return untouched(bytes),
        },
        None => Vec::new(),
    };
    let exports = entries.clone();
    let Some(start) = list.iter().find(|s| s.id == START_SECTION) else {
        return Prepared {
            bytes,
            has_start: false,
            exports,
            imports,
        };
    };
    let mut at = start.payload.start;
    let Some(start_index) = leb_u32(&bytes, &mut at) else {
        return untouched(bytes);
    };
    entries.push((START_EXPORT.to_string(), FUNC_KIND, start_index));
    let replacement = export_section(&entries);
    let mut out = bytes[..8].to_vec();
    for section in &list {
        match section.id {
            EXPORT_SECTION => out.extend_from_slice(&replacement),
            START_SECTION => {
                if export.is_none() {
                    out.extend_from_slice(&replacement);
                }
            },
            _ => out.extend_from_slice(&bytes[section.whole.clone()]),
        }
    }
    Prepared {
        bytes: out,
        has_start: true,
        exports,
        imports,
    }
}
