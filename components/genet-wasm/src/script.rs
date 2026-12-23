use crate::handles::Stats;
use crate::host::Host;
use crate::runtime::Runtime;
use crate::runtime::wasmi::Wasmi;
use crate::value::{Arg, Fault, Ret, Val};

#[derive(Debug)]
pub struct Thrown;

pub trait Imports {
    fn call(&mut self, slot: usize, params: &[Val]) -> Result<Arg, Thrown>;
}

pub enum Refusal {
    Thrown,
    Stopped,
    Fault(Fault),
}

pub trait WasmHost {
    fn plain(&self, native: usize, args: &[Arg]) -> Result<Ret, Fault>;
    fn call(&self, args: &[Arg], imports: &mut dyn Imports) -> Result<Ret, Refusal>;
    fn instantiate(&self, args: &[Arg], imports: &mut dyn Imports) -> Result<Ret, Refusal>;

    fn memory_bytes(&self, memory: usize) -> Option<(*mut u8, usize)>;
    fn memory_maximum(&self, memory: usize) -> Option<u64>;
    fn memory_grow(&self, memory: usize, delta: u64) -> Result<u64, String>;
    fn set_record(&self, memory: usize, resizable: bool, max: usize);
    fn sync_record(&self, memory: usize);
    fn resizable_memory(&self, ptr: *const u8, len: usize, max: Option<usize>) -> Option<usize>;

    fn stats(&self) -> Stats;
    fn set_fuel(&self, fuel: Option<u64>) -> Result<(), String>;

    fn is_live(&self) -> bool {
        let stats = self.stats();
        stats.wrappers + stats.buffers + stats.handles > 0
    }
}

impl<R: Runtime> WasmHost for Host<R> {
    fn plain(&self, native: usize, args: &[Arg]) -> Result<Ret, Fault> {
        Self::NATIVES[native](self, args)
    }

    fn call(&self, args: &[Arg], imports: &mut dyn Imports) -> Result<Ret, Refusal> {
        self.call(args, imports)
    }

    fn instantiate(&self, args: &[Arg], imports: &mut dyn Imports) -> Result<Ret, Refusal> {
        self.instantiate(args, imports)
    }

    fn memory_bytes(&self, memory: usize) -> Option<(*mut u8, usize)> {
        self.memory_bytes(memory)
    }

    fn memory_maximum(&self, memory: usize) -> Option<u64> {
        self.memory_maximum(memory)
    }

    fn memory_grow(&self, memory: usize, delta: u64) -> Result<u64, String> {
        self.memory_grow(memory, delta)
    }

    fn set_record(&self, memory: usize, resizable: bool, max: usize) {
        self.set_record(memory, resizable, max);
    }

    fn sync_record(&self, memory: usize) {
        self.sync_record(memory);
    }

    fn resizable_memory(&self, ptr: *const u8, len: usize, max: Option<usize>) -> Option<usize> {
        self.resizable_memory(ptr, len, max)
    }

    fn stats(&self) -> Stats {
        self.stats()
    }

    fn set_fuel(&self, fuel: Option<u64>) -> Result<(), String> {
        self.runtime().set_fuel(fuel)
    }
}

pub fn wasm_host() -> std::rc::Rc<dyn WasmHost> {
    std::rc::Rc::new(Host::<Wasmi>::new(None))
}
