use std::hash::Hash;

use crate::types::{ExternType, FuncType, GlobalType, MemoryType, TableType, ValType};

pub mod wasmi;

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
}

pub enum Extern<R: Runtime> {
    Func(R::Func),
    Table(R::Table),
    Memory(R::Memory),
    Global(R::Global),
}

pub enum Link<R: Runtime> {
    Script(usize),
    Extern(Extern<R>),
}

pub enum Stop {
    Thrown,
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
    ) -> Result<Vec<Raw<R>>, Stop>;
}

pub trait Runtime: Sized + 'static {
    type Module;
    type Instance: Clone;
    type Func: Clone;
    type Table: Clone;
    type Memory: Clone;
    type Global: Clone;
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
    ) -> Result<Self::Instance, Stop>;
    fn export(&self, instance: &Self::Instance, name: &str) -> Option<Extern<Self>>;

    fn func_new(&self, ty: &FuncType, slot: usize) -> Result<Self::Func, String>;
    fn func_type(&self, func: &Self::Func) -> FuncType;
    fn func_key(&self, func: &Self::Func) -> Self::Key;
    fn call(
        &self,
        func: &Self::Func,
        args: Vec<Raw<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop>;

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

    fn forget_host(&self, slot: usize);
}
