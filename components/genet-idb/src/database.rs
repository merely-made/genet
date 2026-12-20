use std::ops::Bound;

use crate::backend::{Backend, Direction, Overlay};
use crate::error::Error;
use crate::keypath::KeyPath;
use crate::schema::{IndexId, Schema, StoreId};
use crate::value::CloneRecord;

const SCHEMA_VERSION: u8 = 1;
pub(crate) const META: u8 = 0x01;
pub(crate) const RECORD: u8 = 0x02;
pub(crate) const INDEX: u8 = 0x03;
pub(crate) const GENERATOR: u8 = 0x04;

pub(crate) fn prefix(space: u8, id: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(9);
    out.push(space);
    out.extend_from_slice(&id.to_be_bytes());
    out
}

pub(crate) fn join(prefix: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    ReadOnly,
    ReadWrite,
    VersionChange,
}

pub struct Transaction {
    pub mode: Mode,
    pub scope: Vec<StoreId>,
    pub(crate) overlay: Overlay,
    pub(crate) schema: Option<Schema>,
}

pub struct Database {
    pub name: Vec<u16>,
    schema: Schema,
    backend: Box<dyn Backend>,
}

impl Database {
    pub fn open(name: Vec<u16>, backend: Box<dyn Backend>) -> Result<Database, Error> {
        let schema = match backend.get(&[META])? {
            None => Schema::default(),
            Some(bytes) => match bytes.split_first() {
                Some((&SCHEMA_VERSION, body)) => {
                    postcard::from_bytes(body).map_err(|e| Error::Backend(e.to_string()))?
                },
                _ => return Err(Error::Backend("unknown schema format".into())),
            },
        };
        Ok(Database {
            name,
            schema,
            backend,
        })
    }

    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    pub fn version(&self) -> u64 {
        self.schema.version
    }

    pub(crate) fn backend(&self) -> &dyn Backend {
        &*self.backend
    }

    pub fn begin(&self, mode: Mode, scope: Vec<StoreId>) -> Transaction {
        debug_assert!(mode != Mode::VersionChange);
        Transaction {
            mode,
            scope,
            overlay: Overlay::default(),
            schema: None,
        }
    }

    pub fn begin_upgrade(&self, version: u64) -> Transaction {
        let mut schema = self.schema.clone();
        schema.version = version;
        Transaction {
            mode: Mode::VersionChange,
            scope: schema.stores.keys().copied().collect(),
            overlay: Overlay::default(),
            schema: Some(schema),
        }
    }

    pub fn commit(&mut self, mut txn: Transaction) -> Result<(), Error> {
        if let Some(schema) = &txn.schema {
            let mut bytes = vec![SCHEMA_VERSION];
            bytes.extend(postcard::to_stdvec(schema).map_err(|e| Error::Backend(e.to_string()))?);
            txn.overlay.put(vec![META], bytes);
        }
        self.backend.commit(&txn.overlay.writes)?;
        if let Some(schema) = txn.schema.take() {
            self.schema = schema;
        }
        Ok(())
    }

    pub fn schema_for<'a>(&'a self, txn: &'a Transaction) -> &'a Schema {
        txn.schema.as_ref().unwrap_or(&self.schema)
    }

    pub(crate) fn delete_prefix(&self, txn: &mut Transaction, prefix: &[u8]) -> Result<(), Error> {
        let end = crate::range::successor(prefix);
        let mut low = Bound::Included(prefix.to_vec());
        loop {
            let high = end.as_deref().map_or(Bound::Unbounded, Bound::Excluded);
            let found = txn.overlay.seek(
                self.backend(),
                low.as_ref().map(Vec::as_slice),
                high,
                Direction::Forward,
            )?;
            let Some((key, _)) = found else { return Ok(()) };
            txn.overlay.delete(key.clone());
            low = Bound::Excluded(key);
        }
    }

    fn upgrade_schema<'a>(&self, txn: &'a mut Transaction) -> Result<&'a mut Schema, Error> {
        txn.schema.as_mut().ok_or(Error::InvalidState)
    }

    pub fn create_store(
        &self,
        txn: &mut Transaction,
        name: Vec<u16>,
        key_path: Option<KeyPath>,
        auto_increment: bool,
    ) -> Result<StoreId, Error> {
        let id = self
            .upgrade_schema(txn)?
            .create_store(name, key_path, auto_increment)?;
        txn.scope.push(id);
        Ok(id)
    }

    pub fn delete_store(&self, txn: &mut Transaction, store: StoreId) -> Result<(), Error> {
        let indexes: Vec<IndexId> = self
            .upgrade_schema(txn)?
            .indexes_of(store)
            .map(|(id, _)| id)
            .collect();
        self.upgrade_schema(txn)?.delete_store(store)?;
        self.delete_prefix(txn, &prefix(RECORD, store))?;
        for index in indexes {
            self.delete_prefix(txn, &prefix(INDEX, index))?;
        }
        txn.overlay.delete(prefix(GENERATOR, store));
        txn.scope.retain(|&s| s != store);
        Ok(())
    }

    pub fn rename_store(
        &self,
        txn: &mut Transaction,
        store: StoreId,
        name: Vec<u16>,
    ) -> Result<(), Error> {
        self.upgrade_schema(txn)?.rename_store(store, name)
    }

    pub fn create_index(
        &self,
        txn: &mut Transaction,
        store: StoreId,
        name: Vec<u16>,
        key_path: KeyPath,
        unique: bool,
        multi_entry: bool,
    ) -> Result<IndexId, Error> {
        let id =
            self.upgrade_schema(txn)?
                .create_index(store, name, key_path, unique, multi_entry)?;
        Ok(id)
    }

    pub fn populate_index(&self, txn: &mut Transaction, index: IndexId) -> Result<(), Error> {
        let meta = self.schema_for(txn).index(index)?.clone();
        let records = prefix(RECORD, meta.store);
        let end = crate::range::successor(&records);
        let mut low = Bound::Included(records.clone());
        loop {
            let high = end.as_deref().map_or(Bound::Unbounded, Bound::Excluded);
            let found = txn.overlay.seek(
                self.backend(),
                low.as_ref().map(Vec::as_slice),
                high,
                Direction::Forward,
            )?;
            let Some((key, bytes)) = found else {
                return Ok(());
            };
            let record =
                CloneRecord::from_bytes(&bytes).map_err(|e| Error::Backend(format!("{e:?}")))?;
            let primary = &key[records.len()..];
            crate::store::add_index_entries(self, txn, index, &meta, &record, primary)?;
            low = Bound::Excluded(key);
        }
    }

    pub fn delete_index(&self, txn: &mut Transaction, index: IndexId) -> Result<(), Error> {
        self.upgrade_schema(txn)?.delete_index(index)?;
        self.delete_prefix(txn, &prefix(INDEX, index))
    }

    pub fn rename_index(
        &self,
        txn: &mut Transaction,
        index: IndexId,
        name: Vec<u16>,
    ) -> Result<(), Error> {
        self.upgrade_schema(txn)?.rename_index(index, name)
    }
}
