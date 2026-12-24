use std::hash::Hasher;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ::wasmtime::{
    self as vm, AnyRef, AsContext, AsContextMut, ExternRef, HeapTopType, I31, OwnedRooted, Rooted,
    Val,
};

use super::hosts::Host;
use super::store::{Cx, Data};
use super::{Raw, Wasmtime};

pub(super) struct Canary(pub(super) Arc<AtomicBool>);

impl Drop for Canary {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Address(u64);

impl Hasher for Address {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = self.0 << 8 | u64::from(*byte);
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.0 = u64::from(n);
    }
}

fn slot(cx: &Cx<'_>, host: Rooted<ExternRef>) -> vm::Result<Option<usize>> {
    let data = host.data(cx.as_context())?;
    let host = data.and_then(|data| data.downcast_ref::<Host>());
    Ok(host.map(|host| host.slot))
}

fn lift_any(mut cx: Cx<'_>, any: Rooted<AnyRef>) -> vm::Result<Raw<Wasmtime>> {
    if let Some(n) = any.as_i31(&cx)? {
        return Ok(Raw::I31(n.get_i32()));
    }
    if any.is_struct(&cx)? {
        return Ok(Raw::Struct(any.to_owned_rooted(&mut cx)?));
    }
    if any.is_array(&cx)? {
        return Ok(Raw::Array(any.to_owned_rooted(&mut cx)?));
    }
    let host = ExternRef::convert_any(&mut cx, any)?;
    match slot(&cx, host)? {
        Some(slot) => Ok(Raw::Host(slot)),
        None => Err(vm::Error::msg("a reference no script value stands for")),
    }
}

pub(super) fn lift(mut cx: Cx<'_>, value: &Val) -> vm::Result<Raw<Wasmtime>> {
    Ok(match value {
        Val::I32(n) => Raw::I32(*n),
        Val::I64(n) => Raw::I64(*n),
        Val::F32(bits) => Raw::F32(f32::from_bits(*bits)),
        Val::F64(bits) => Raw::F64(f64::from_bits(*bits)),
        Val::V128(_) => Raw::V128,
        Val::FuncRef(Some(func)) => Raw::Func(*func),
        Val::ExternRef(Some(host)) => match slot(&cx, *host)? {
            Some(slot) => Raw::Host(slot),
            None => {
                let any = AnyRef::convert_extern(&mut cx, *host)?;
                lift_any(cx, any)?
            },
        },
        Val::AnyRef(Some(any)) => lift_any(cx, *any)?,
        Val::ExnRef(Some(exn)) => Raw::Exn(exn.to_owned_rooted(&mut cx)?),
        Val::FuncRef(None)
        | Val::ExternRef(None)
        | Val::AnyRef(None)
        | Val::ExnRef(None)
        | Val::ContRef(_) => Raw::Null,
    })
}

pub(super) fn lift_all(
    cx: &mut impl AsContextMut<Data = Data>,
    values: &[Val],
) -> vm::Result<Vec<Raw<Wasmtime>>> {
    values
        .iter()
        .map(|value| lift(cx.as_context_mut(), value))
        .collect()
}

pub(super) fn lower(mut cx: Cx<'_>, value: Raw<Wasmtime>, ty: &vm::ValType) -> vm::Result<Val> {
    let as_extern = match ty {
        vm::ValType::Ref(ty) => ty.heap_type().top() == HeapTopType::Extern,
        _ => false,
    };
    let any = match value {
        Raw::I32(n) => return Ok(Val::I32(n)),
        Raw::I64(n) => return Ok(Val::I64(n)),
        Raw::F32(n) => return Ok(Val::F32(n.to_bits())),
        Raw::F64(n) => return Ok(Val::F64(n.to_bits())),
        Raw::V128 => return Ok(Val::V128(0u128.into())),
        Raw::Func(func) => return Ok(Val::FuncRef(Some(func))),
        Raw::Exn(exn) => return Ok(Val::ExnRef(Some(exn.to_rooted(&mut cx)))),
        Raw::Null => {
            return match ty {
                vm::ValType::Ref(ty) => Ok(Val::null_ref(ty.heap_type())),
                _ => Err(vm::Error::msg("a null where a number belongs")),
            };
        },
        Raw::Host(slot) => {
            let host = cx.data().hosts.refer(slot);
            let host = ExternRef::new(&mut cx, host)?;
            if as_extern {
                return Ok(Val::ExternRef(Some(host)));
            }
            AnyRef::convert_extern(&mut cx, host)?
        },
        Raw::I31(n) => AnyRef::from_i31(&mut cx, I31::wrapping_i32(n)),
        Raw::Struct(object) | Raw::Array(object) => object.to_rooted(&mut cx),
    };
    Ok(if as_extern {
        Val::ExternRef(Some(ExternRef::convert_any(&mut cx, any)?))
    } else {
        Val::AnyRef(Some(any))
    })
}

pub(super) fn lower_all(
    cx: &mut impl AsContextMut<Data = Data>,
    values: Vec<Raw<Wasmtime>>,
    types: impl Iterator<Item = vm::ValType>,
) -> vm::Result<Vec<Val>> {
    values
        .into_iter()
        .zip(types)
        .map(|(value, ty)| lower(cx.as_context_mut(), value, &ty))
        .collect()
}

pub(super) fn address<T: vm::GcRef>(cx: &Cx<'_>, object: &OwnedRooted<T>) -> u64 {
    let mut address = Address::default();
    object.ref_hash(cx, &mut address);
    address.finish()
}
