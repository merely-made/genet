use wasmi::{Global, GlobalType, Mutability, Ref, RefType, Table, TableType, Val};

use crate::host::WasmHost;

pub fn val_ref(value: Val) -> Option<Ref> {
    match value {
        Val::FuncRef(r) => Some(Ref::Func(r)),
        Val::ExternRef(r) => Some(Ref::Extern(r)),
        _ => None,
    }
}

pub fn table_type_of(
    element: RefType,
    initial: u64,
    maximum: Option<u64>,
    is64: bool,
) -> Option<TableType> {
    if maximum.is_some_and(|max| max < initial) {
        return None;
    }
    if is64 {
        return Some(TableType::new64(element, initial, maximum));
    }
    let maximum = maximum.map(u32::try_from).transpose().ok()?;
    Some(TableType::new(
        element,
        u32::try_from(initial).ok()?,
        maximum,
    ))
}

impl<V> WasmHost<V> {
    pub fn global_new(&self, value: Val, mutable: bool) -> usize {
        let mutability = if mutable {
            Mutability::Var
        } else {
            Mutability::Const
        };
        let global = Global::new(&mut *self.store.borrow_mut(), value, mutability);
        self.globals.borrow_mut().insert(global)
    }

    fn global(&self, handle: usize) -> Option<Global> {
        self.globals.borrow().copied(handle)
    }

    pub fn global_type(&self, handle: usize) -> Option<GlobalType> {
        Some(self.global(handle)?.ty(&*self.store.borrow()))
    }

    pub fn global_get(&self, handle: usize) -> Option<Val> {
        Some(self.global(handle)?.get(&*self.store.borrow()))
    }

    pub fn global_set(&self, handle: usize, value: Val) -> Result<(), String> {
        let global = self.global(handle).ok_or("not a global")?;
        global
            .set(&mut *self.store.borrow_mut(), value)
            .map_err(|e| e.to_string())
    }

    pub fn table_new(&self, ty: TableType, init: Ref) -> Result<usize, String> {
        let table =
            Table::new(&mut *self.store.borrow_mut(), ty, init).map_err(|e| e.to_string())?;
        Ok(self.tables.borrow_mut().insert(table))
    }

    fn table(&self, handle: usize) -> Option<Table> {
        self.tables.borrow().copied(handle)
    }

    pub fn table_type(&self, handle: usize) -> Option<TableType> {
        Some(self.table(handle)?.ty(&*self.store.borrow()))
    }

    pub fn table_size(&self, handle: usize) -> Option<u64> {
        Some(self.table(handle)?.size(&*self.store.borrow()))
    }

    pub fn table_get(&self, handle: usize, index: u64) -> Option<Option<Ref>> {
        Some(self.table(handle)?.get(&*self.store.borrow(), index))
    }

    pub fn table_set(&self, handle: usize, index: u64, value: Ref) -> Result<(), String> {
        let table = self.table(handle).ok_or("not a table")?;
        table
            .set(&mut *self.store.borrow_mut(), index, value)
            .map_err(|e| e.to_string())
    }

    pub fn table_grow(&self, handle: usize, delta: u64, init: Ref) -> Result<u64, String> {
        let table = self.table(handle).ok_or("not a table")?;
        table
            .grow(&mut *self.store.borrow_mut(), delta, init)
            .map_err(|e| e.to_string())
    }
}
