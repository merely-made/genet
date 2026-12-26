use std::sync::Arc;

use redb::{ReadableDatabase, ReadableTable, TableDefinition, TableError};

use crate::area::{Area, Text};
use crate::keeper::{Batch, Size, Store};

const ITEMS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("areas.items");
const SIZES: TableDefinition<&str, (u64, u64)> = TableDefinition::new("areas.sizes");
const UTF8: u8 = 1;
const UTF16: u8 = 2;

fn fail(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn place(key: &str, name: &[u16]) -> Vec<u8> {
    let mut place = Vec::with_capacity(key.len() + 1 + name.len() * 2);
    place.extend_from_slice(key.as_bytes());
    place.push(0);
    place.extend(name.iter().flat_map(|unit| unit.to_be_bytes()));
    place
}

fn room(key: &str) -> (Vec<u8>, Vec<u8>) {
    let start = place(key, &[]);
    let mut end = start.clone();
    *end.last_mut().expect("a place ends with a mark") = 1;
    (start, end)
}

fn units(bytes: &[u8]) -> Text {
    let (pairs, _) = bytes.as_chunks::<2>();
    pairs.iter().map(|pair| u16::from_be_bytes(*pair)).collect()
}

fn encoded(text: &[u16]) -> Vec<u8> {
    match String::from_utf16(text) {
        Ok(text) => {
            let mut bytes = Vec::with_capacity(1 + text.len());
            bytes.push(UTF8);
            bytes.extend_from_slice(text.as_bytes());
            bytes
        },
        Err(_) => std::iter::once(UTF16)
            .chain(text.iter().flat_map(|unit| unit.to_be_bytes()))
            .collect(),
    }
}

fn decoded(bytes: &[u8]) -> Result<Text, String> {
    match bytes.split_first() {
        Some((&UTF8, text)) => {
            let text = std::str::from_utf8(text).map_err(fail)?;
            Ok(text.encode_utf16().collect())
        },
        Some((&UTF16, pairs)) => Ok(units(pairs)),
        _ => Err("an item was written by a newer version".into()),
    }
}

pub(crate) struct AreaFile(pub(crate) Arc<redb::Database>);

impl Store for AreaFile {
    fn read(&self, key: &str) -> Result<Area, String> {
        let read = self.0.begin_read().map_err(fail)?;
        let table = match read.open_table(ITEMS) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(Area::default()),
            Err(error) => return Err(fail(error)),
        };
        let (start, end) = room(key);
        let items = table
            .range(start.as_slice()..end.as_slice())
            .map_err(fail)?;
        items
            .map(|item| {
                let (place, value) = item.map_err(fail)?;
                Ok((
                    units(&place.value()[start.len()..]),
                    decoded(value.value())?,
                ))
            })
            .collect()
    }

    fn sizes(&self) -> Result<Vec<(Arc<str>, Size)>, String> {
        let read = self.0.begin_read().map_err(fail)?;
        let table = match read.open_table(SIZES) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
            Err(error) => return Err(fail(error)),
        };
        let sizes = table.iter().map_err(fail)?;
        sizes
            .map(|size| {
                let (key, size) = size.map_err(fail)?;
                let (items, units) = size.value();
                let known = |count| usize::try_from(count).unwrap_or(usize::MAX);
                let size = Size {
                    items: known(items),
                    units: known(units),
                };
                Ok((key.value().into(), size))
            })
            .collect()
    }

    fn save(&self, batch: &Batch) -> Result<(), String> {
        let write = self.0.begin_write().map_err(fail)?;
        {
            let mut items = write.open_table(ITEMS).map_err(fail)?;
            let mut sizes = write.open_table(SIZES).map_err(fail)?;
            for (key, unsaved) in batch {
                if unsaved.cleared {
                    let (start, end) = room(key);
                    items
                        .retain_in(start.as_slice()..end.as_slice(), |_, _| false)
                        .map_err(fail)?;
                }
                for (name, value) in &unsaved.items {
                    let place = place(key, name);
                    match value {
                        Some(value) => {
                            items
                                .insert(place.as_slice(), encoded(value).as_slice())
                                .map_err(fail)?;
                        },
                        None => {
                            items.remove(place.as_slice()).map_err(fail)?;
                        },
                    }
                }
                let Size {
                    items: count,
                    units,
                } = unsaved.size;
                if count == 0 {
                    sizes.remove(&**key).map_err(fail)?;
                } else {
                    sizes
                        .insert(&**key, (count as u64, units as u64))
                        .map_err(fail)?;
                }
            }
        }
        write.commit().map_err(fail)
    }
}
