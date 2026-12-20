use std::ops::Bound;
use std::path::Path;
use std::sync::Arc;

use redb::{ReadableDatabase, TableDefinition, TableError, TableHandle};

use crate::backend::{Backend, Batch, Direction, Entry};
use crate::error::Error;
use crate::service::Provider;

type Table<'a> = TableDefinition<'a, &'static [u8], &'static [u8]>;

fn fail(error: impl std::fmt::Display) -> Error {
    Error::Backend(error.to_string())
}

fn hex(bytes: impl IntoIterator<Item = u8>) -> String {
    bytes.into_iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

fn table_name(key: &str, name: &[u16]) -> String {
    let units = name.iter().flat_map(|u| u.to_be_bytes());
    format!("idb.{}.{}", hex(key.bytes()), hex(units))
}

pub struct RedbProvider {
    db: Arc<redb::Database>,
}

impl RedbProvider {
    pub fn open(path: &Path) -> Result<Self, Error> {
        Ok(RedbProvider {
            db: Arc::new(redb::Database::create(path).map_err(fail)?),
        })
    }

    fn backend(&self, key: &str, name: &[u16]) -> Box<dyn Backend> {
        Box::new(RedbBackend {
            db: Arc::clone(&self.db),
            table: table_name(key, name),
        })
    }

    fn exists(&self, table: &str) -> Result<bool, Error> {
        let read = self.db.begin_read().map_err(fail)?;
        match read.open_table(Table::new(table)) {
            Ok(_) => Ok(true),
            Err(TableError::TableDoesNotExist(_)) => Ok(false),
            Err(error) => Err(fail(error)),
        }
    }
}

impl Provider for RedbProvider {
    fn existing(&mut self, key: &str, name: &[u16]) -> Result<Option<Box<dyn Backend>>, Error> {
        Ok(self
            .exists(&table_name(key, name))?
            .then(|| self.backend(key, name)))
    }

    fn create(&mut self, key: &str, name: &[u16]) -> Result<Box<dyn Backend>, Error> {
        let write = self.db.begin_write().map_err(fail)?;
        write
            .open_table(Table::new(&table_name(key, name)))
            .map_err(fail)?;
        write.commit().map_err(fail)?;
        Ok(self.backend(key, name))
    }

    fn delete(&mut self, key: &str, name: &[u16]) -> Result<(), Error> {
        let write = self.db.begin_write().map_err(fail)?;
        write
            .delete_table(Table::new(&table_name(key, name)))
            .map_err(fail)?;
        write.commit().map_err(fail)
    }

    fn names(&mut self, key: &str) -> Result<Vec<Vec<u16>>, Error> {
        let prefix = format!("idb.{}.", hex(key.bytes()));
        let read = self.db.begin_read().map_err(fail)?;
        let tables = read.list_tables().map_err(fail)?;
        Ok(tables
            .filter_map(|table| {
                let bytes = unhex(table.name().strip_prefix(&prefix)?)?;
                let (units, _) = bytes.as_chunks::<2>();
                Some(units.iter().map(|u| u16::from_be_bytes(*u)).collect())
            })
            .collect())
    }
}

struct RedbBackend {
    db: Arc<redb::Database>,
    table: String,
}

impl Backend for RedbBackend {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        let read = self.db.begin_read().map_err(fail)?;
        let table = match read.open_table(Table::new(&self.table)) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(None),
            Err(error) => return Err(fail(error)),
        };
        Ok(table.get(key).map_err(fail)?.map(|v| v.value().to_vec()))
    }

    fn seek(
        &self,
        lower: Bound<&[u8]>,
        upper: Bound<&[u8]>,
        direction: Direction,
    ) -> Result<Option<Entry>, Error> {
        if let (Bound::Included(l) | Bound::Excluded(l), Bound::Included(u) | Bound::Excluded(u)) =
            (lower, upper)
            && (l > u
                || (l == u
                    && !(matches!(lower, Bound::Included(_))
                        && matches!(upper, Bound::Included(_)))))
        {
            return Ok(None);
        }
        let read = self.db.begin_read().map_err(fail)?;
        let table = match read.open_table(Table::new(&self.table)) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(None),
            Err(error) => return Err(fail(error)),
        };
        let mut range = table.range::<&[u8]>((lower, upper)).map_err(fail)?;
        let found = match direction {
            Direction::Forward => range.next(),
            Direction::Reverse => range.next_back(),
        };
        found
            .transpose()
            .map_err(fail)
            .map(|e| e.map(|(k, v)| (k.value().to_vec(), v.value().to_vec())))
    }

    fn commit(&mut self, batch: &Batch) -> Result<(), Error> {
        let write = self.db.begin_write().map_err(fail)?;
        {
            let mut table = write.open_table(Table::new(&self.table)).map_err(fail)?;
            for (key, value) in batch {
                match value {
                    Some(value) => {
                        table.insert(key.as_slice(), value.as_slice()).map_err(fail)?;
                    },
                    None => {
                        table.remove(key.as_slice()).map_err(fail)?;
                    },
                }
            }
        }
        write.commit().map_err(fail)
    }
}

#[cfg(test)]
#[path = "redb_store_tests.rs"]
mod tests;
