use std::hash::Hash;

use crate::types::{ExternType, FuncType, GlobalType, MemoryType, RefType, TableType, ValType};

pub mod wasmi;
#[cfg(feature = "wasmtime")]
pub mod wasmtime;

pub const FUEL_EXHAUSTED: &str = "fuel exhausted";

#[derive(Clone, Debug)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub ty: ExternType,
}

#[derive(Clone, Debug)]
pub struct Export {
    pub name: String,
    pub index: u32,
    pub ty: ExternType,
}

pub struct Compiled<R: Runtime> {
    pub module: R::Module,
    pub imports: Vec<Import>,
    pub exports: Vec<Export>,
}

pub enum Raw<R: Runtime> {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    V128,
    Null,
    Func(R::Func),
    Host(usize),
    I31(i32),
    Struct(R::Object),
    Array(R::Object),
    Exn(R::Exn),
}

impl<R: Runtime> Clone for Raw<R> {
    fn clone(&self) -> Self {
        match self {
            Self::I32(n) => Self::I32(*n),
            Self::I64(n) => Self::I64(*n),
            Self::F32(n) => Self::F32(*n),
            Self::F64(n) => Self::F64(*n),
            Self::V128 => Self::V128,
            Self::Null => Self::Null,
            Self::Func(func) => Self::Func(func.clone()),
            Self::Host(slot) => Self::Host(*slot),
            Self::I31(n) => Self::I31(*n),
            Self::Struct(object) => Self::Struct(object.clone()),
            Self::Array(object) => Self::Array(object.clone()),
            Self::Exn(exn) => Self::Exn(exn.clone()),
        }
    }
}

pub enum Extern<R: Runtime> {
    Func(R::Func),
    Table(R::Table),
    Memory(R::Memory),
    Global(R::Global),
    Tag(R::Tag),
}

pub enum Link<R: Runtime> {
    Script(usize),
    Extern(Extern<R>),
}

pub enum Stop<R: Runtime> {
    Thrown,
    Raised(R::Exn),
    Pause,
    Paused(R::Paused),
    Link(String),
    Trap(String),
    Overflow(String),
}

pub trait Script<R: Runtime> {
    fn call(
        &mut self,
        slot: usize,
        params: Vec<Raw<R>>,
        results: &[ValType],
    ) -> Result<Vec<Raw<R>>, Stop<R>>;
}

pub trait Runtime: Sized + 'static {
    const HAS_GC: bool;
    const HAS_EXCEPTIONS: bool;
    const HAS_PAUSES: bool;

    type Module;
    type Instance: Clone;
    type Func: Clone;
    type Table: Clone;
    type Memory: Clone;
    type Global: Clone;
    type Tag: Clone;
    type Exn: Clone;
    type Object: Clone;
    type Paused;
    type Key: Clone + Eq + Hash;

    fn new(fuel: Option<u64>) -> Self;
    fn fuel(&self) -> Option<u64>;
    fn set_fuel(&self, fuel: Option<u64>) -> Result<(), String>;

    fn compile(&self, bytes: &[u8]) -> Result<Compiled<Self>, String>;
    fn instantiate(
        &self,
        module: &Self::Module,
        links: Vec<Link<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Self::Instance, Stop<Self>>;
    fn export(&self, instance: &Self::Instance, name: &str) -> Option<Extern<Self>>;
    fn imports_func(&self, module: &Self::Module, import: usize, ty: &FuncType) -> bool;

    fn func_new(&self, ty: &FuncType, slot: usize) -> Result<Self::Func, String>;
    fn func_type(&self, func: &Self::Func) -> FuncType;
    fn func_key(&self, func: &Self::Func) -> Self::Key;
    fn call(
        &self,
        func: &Self::Func,
        args: Vec<Raw<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop<Self>>;
    fn awaited(paused: &Self::Paused) -> &[ValType];
    fn resume(
        &self,
        paused: Self::Paused,
        answer: Result<Vec<Raw<Self>>, Stop<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop<Self>>;

    fn memory_new(&self, ty: &MemoryType) -> Result<Self::Memory, String>;
    fn memory_type(&self, memory: &Self::Memory) -> MemoryType;
    fn memory_grow(&self, memory: &Self::Memory, delta: u64) -> Result<u64, String>;
    fn memory_bytes(&self, memory: &Self::Memory) -> (*mut u8, usize);

    fn table_new(&self, ty: &TableType, init: Raw<Self>) -> Result<Self::Table, String>;
    fn table_type(&self, table: &Self::Table) -> TableType;
    fn table_size(&self, table: &Self::Table) -> u64;
    fn table_get(&self, table: &Self::Table, index: u64) -> Option<Raw<Self>>;
    fn table_set(&self, table: &Self::Table, index: u64, value: Raw<Self>) -> Result<(), String>;
    fn table_grow(&self, table: &Self::Table, delta: u64, init: Raw<Self>) -> Result<u64, String>;

    fn global_new(&self, ty: &GlobalType, value: Raw<Self>) -> Result<Self::Global, String>;
    fn global_type(&self, global: &Self::Global) -> GlobalType;
    fn global_get(&self, global: &Self::Global) -> Raw<Self>;
    fn global_set(&self, global: &Self::Global, value: Raw<Self>) -> Result<(), String>;

    fn tag_new(&self, params: &[ValType]) -> Result<Self::Tag, String>;
    fn tag_type(&self, tag: &Self::Tag) -> Vec<ValType>;
    fn tag_key(&self, tag: &Self::Tag) -> Self::Key;

    fn exn_new(&self, tag: &Self::Tag, payload: Vec<Raw<Self>>) -> Result<Self::Exn, String>;
    fn exn_tag(&self, exn: &Self::Exn) -> Self::Tag;
    fn exn_payload(&self, exn: &Self::Exn) -> Vec<Raw<Self>>;
    fn exn_key(&self, exn: &Self::Exn) -> Self::Key;

    fn object_key(&self, object: &Self::Object) -> Self::Key;
    fn matches(&self, value: Raw<Self>, ty: RefType) -> bool;
    fn chars(&self) -> Option<RefType>;
    fn read_chars(&self, object: &Self::Object, start: u32, end: u32) -> Option<Vec<u16>>;
    fn write_chars(&self, object: &Self::Object, start: u32, chars: &[u16]) -> bool;
    fn moved(&self) -> bool;

    fn host_new(&self, slot: usize);
    fn host_drop(&self, slot: usize);
    fn idle_hosts(&self, collect: bool) -> Vec<usize>;
}
