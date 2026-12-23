use crate::PAGE;
use crate::host::Host;
use crate::json;
use crate::runtime::Runtime;
use crate::types::{FuncType, GlobalType, Limits, MemoryType, TableType, type_list};
use crate::value::{Arg, Fault, Ret, Val, type_fault};

pub(crate) type Native<R> = fn(&Host<R>, &[Arg]) -> Result<Ret, Fault>;

macro_rules! natives {
    ($($name:literal $length:literal $native:ident;)*) => {
        pub const PLAIN: &[(&str, u32)] = &[$(($name, $length)),*];

        impl<R: Runtime> Host<R> {
            pub(crate) const NATIVES: &'static [Native<R>] = &[$($native::<R>),*];
        }
    };
}

natives! {
    "Compile" 1 compile;
    "Describe" 1 describe;
    "CustomSection" 3 custom_section;
    "ExportOf" 3 export_of;
    "Signature" 1 signature;
    "Stopped" 0 stopped;
    "ResultAt" 1 result_at;
    "Stage" 0 stage;
    "FuncNew" 3 func_new;
    "MemoryNew" 3 memory_new;
    "MemoryGrow" 2 memory_grow;
    "MemoryType" 1 memory_type;
    "Stale" 1 stale;
    "Retain" 2 retain;
    "Release" 3 release;
    "Hold" 0 hold;
    "GlobalNew" 3 global_new;
    "GlobalGet" 1 global_get;
    "GlobalSet" 2 global_set;
    "GlobalType" 1 global_type;
    "TableNew" 5 table_new;
    "TableGet" 2 table_get;
    "TableSet" 3 table_set;
    "TableGrow" 3 table_grow;
    "TableLength" 1 table_length;
    "TableType" 1 table_type;
}

fn handle(args: &[Arg], at: usize, what: &str) -> Result<usize, Fault> {
    match args.get(at).and_then(Arg::handle) {
        Some(handle) => Ok(handle),
        None => type_fault(&format!("not a {what} handle")),
    }
}

fn count(args: &[Arg], at: usize) -> Result<u64, Fault> {
    match args.get(at).and_then(Arg::count) {
        Some(count) => Ok(count),
        None => type_fault("expected a count"),
    }
}

fn text(args: &[Arg], at: usize) -> Result<&str, Fault> {
    match args.get(at).and_then(Arg::text) {
        Some(text) => Ok(text),
        None => type_fault("expected a string"),
    }
}

fn is_true(args: &[Arg], at: usize) -> bool {
    args.get(at).is_some_and(Arg::is_true)
}

fn known<T>(found: Option<T>, what: &str) -> Result<T, Fault> {
    match found {
        Some(found) => Ok(found),
        None => type_fault(&format!("not a {what} handle")),
    }
}

fn limits(args: &[Arg], at: usize, is64: bool) -> Result<Limits, Fault> {
    let maximum = match args.get(at + 1) {
        None | Some(Arg::Undefined) => None,
        Some(_) => Some(count(args, at + 1)?),
    };
    Ok(Limits {
        minimum: count(args, at)?,
        maximum,
        is64,
    })
}

fn wrong_type() -> Fault {
    Fault::Type("a value of the wrong type".to_string())
}

fn compile<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let Some(Arg::Bytes(bytes)) = args.first() else {
        return type_fault("expected a Uint8Array");
    };
    Ok(match host.compile(bytes) {
        Ok(module) => Ret::handle(module),
        Err(message) => Ret::Text(message),
    })
}

fn describe<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let module = handle(args, 0, "module")?;
    known(host.describe(module), "module").map(Ret::Text)
}

fn custom_section<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let module = handle(args, 0, "module")?;
    let nth = handle(args, 2, "section")?;
    let section = args
        .get(1)
        .and_then(Arg::text)
        .and_then(|name| host.custom_section(module, name, nth));
    Ok(section.map_or(Ret::Undefined, Ret::Bytes))
}

fn export_of<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let instance = handle(args, 0, "instance")?;
    let name = text(args, 1)?;
    let kind = u8::try_from(handle(args, 2, "kind")?).map_err(|_| wrong_type())?;
    Ok(host
        .export_of(instance, name, kind)
        .map_or(Ret::Undefined, Ret::handle))
}

fn signature<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let func = handle(args, 0, "function")?;
    known(host.signature(func), "function").map(Ret::Text)
}

fn stopped<R: Runtime>(host: &Host<R>, _: &[Arg]) -> Result<Ret, Fault> {
    Ok(Ret::Text(host.stopped.take()))
}

fn result_at<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let at = handle(args, 0, "result")?;
    let value = host.results.borrow().get(at).copied();
    Ok(value.map_or(Ret::Undefined, Ret::from))
}

fn stage<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    host.staged.replace(args.to_vec());
    Ok(Ret::Undefined)
}

fn func_new<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let params = type_list(text(args, 0)?);
    let results = type_list(text(args, 1)?);
    let Some((params, results)) = params.zip(results) else {
        return type_fault("expected value types");
    };
    let slot = handle(args, 2, "script function")?;
    let func = host
        .runtime()
        .func_new(&FuncType { params, results }, slot)
        .map_err(Fault::Type)?;
    Ok(Ret::handle(host.func_handle(func, None)))
}

fn memory_new<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let ty = MemoryType {
        limits: limits(args, 0, is_true(args, 2))?,
        shared: false,
    };
    let memory = host.runtime().memory_new(&ty).map_err(Fault::Range)?;
    Ok(Ret::handle(host.push_memory(memory)))
}

fn memory_grow<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let memory = handle(args, 0, "memory")?;
    let old = host
        .memory_grow(memory, count(args, 1)?)
        .map_err(Fault::Range)?;
    Ok(Ret::Number(old as f64))
}

fn memory_type<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let memory = known(host.memory(handle(args, 0, "memory")?), "memory")?;
    let runtime = host.runtime();
    let mut ty = runtime.memory_type(&memory);
    ty.limits.minimum = runtime.memory_bytes(&memory).1 as u64 / PAGE;
    Ok(Ret::Text(json::memory(&ty)))
}

fn stale<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let list: Vec<String> = host
        .stale(args.first().and_then(Arg::handle))
        .into_iter()
        .map(|(memory, detach)| format!("{}{memory}", if detach { 'd' } else { 'r' }))
        .collect();
    Ok(Ret::Text(list.join(",")))
}

fn kind_and_handle(args: &[Arg]) -> Result<(u8, usize), Fault> {
    let kind = u8::try_from(handle(args, 0, "kind")?).map_err(|_| wrong_type())?;
    Ok((kind, handle(args, 1, "WebAssembly")?))
}

fn retain<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let (kind, handle) = kind_and_handle(args)?;
    host.retain(kind, handle);
    Ok(Ret::Undefined)
}

fn release<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let (kind, handle) = kind_and_handle(args)?;
    let left = host.release(kind, handle, is_true(args, 2));
    let list: Vec<String> = left.iter().map(|memory| format!("d{memory}")).collect();
    Ok(Ret::Text(list.join(",")))
}

fn hold<R: Runtime>(host: &Host<R>, _: &[Arg]) -> Result<Ret, Fault> {
    Ok(Ret::handle(host.host_new()))
}

fn global_new<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let content = text(args, 0)?.parse().map_err(|()| wrong_type())?;
    let ty = GlobalType {
        content,
        mutable: is_true(args, 1),
    };
    let value = args
        .get(2)
        .and_then(|value| host.raw(Val::from_arg(value, content)?));
    let value = value.ok_or_else(wrong_type)?;
    let global = host.runtime().global_new(&ty, value).map_err(Fault::Type)?;
    Ok(Ret::handle(host.globals.borrow_mut().insert(global)))
}

fn global<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<R::Global, Fault> {
    let handle = handle(args, 0, "global")?;
    known(host.globals.borrow().cloned(handle), "global")
}

fn global_get<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let value = host.runtime().global_get(&global(host, args)?);
    Ok(host.val(value).into())
}

fn global_set<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let global = global(host, args)?;
    let runtime = host.runtime();
    let content = runtime.global_type(&global).content;
    let value = args
        .get(1)
        .and_then(|value| host.raw(Val::from_arg(value, content)?));
    runtime
        .global_set(&global, value.ok_or_else(wrong_type)?)
        .map_err(Fault::Type)?;
    Ok(Ret::Undefined)
}

fn global_type<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let ty = host.runtime().global_type(&global(host, args)?);
    Ok(Ret::Text(json::global(&ty)))
}

fn table_new<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let element = text(args, 0)?.parse().map_err(|()| wrong_type())?;
    let ty = TableType {
        element,
        limits: limits(args, 1, is_true(args, 4))?,
    };
    let init = args.get(3).and_then(|value| element_arg(host, value));
    let table = host
        .runtime()
        .table_new(&ty, init.ok_or_else(wrong_type)?)
        .map_err(Fault::Range)?;
    Ok(Ret::handle(host.tables.borrow_mut().insert(table)))
}

fn element_arg<R: Runtime>(host: &Host<R>, value: &Arg) -> Option<crate::runtime::Raw<R>> {
    host.raw(Val::reference(value)?)
}

fn table<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<R::Table, Fault> {
    let handle = handle(args, 0, "table")?;
    known(host.tables.borrow().cloned(handle), "table")
}

fn table_get<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let element = host
        .runtime()
        .table_get(&table(host, args)?, count(args, 1)?);
    match element {
        Some(element) => Ok(host.val(element).into()),
        None => Err(Fault::Range("table index out of bounds".to_string())),
    }
}

fn table_set<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let table = table(host, args)?;
    let value = args.get(2).and_then(|value| element_arg(host, value));
    host.runtime()
        .table_set(&table, count(args, 1)?, value.ok_or_else(wrong_type)?)
        .map_err(Fault::Range)?;
    Ok(Ret::Undefined)
}

fn table_grow<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let table = table(host, args)?;
    let init = args.get(2).and_then(|value| element_arg(host, value));
    let old = host
        .runtime()
        .table_grow(&table, count(args, 1)?, init.ok_or_else(wrong_type)?)
        .map_err(Fault::Range)?;
    Ok(Ret::Number(old as f64))
}

fn table_length<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let size = host.runtime().table_size(&table(host, args)?);
    Ok(Ret::Number(size as f64))
}

fn table_type<R: Runtime>(host: &Host<R>, args: &[Arg]) -> Result<Ret, Fault> {
    let table = table(host, args)?;
    let runtime = host.runtime();
    let mut ty = runtime.table_type(&table);
    ty.limits.minimum = runtime.table_size(&table);
    Ok(Ret::Text(json::table(&ty)))
}
