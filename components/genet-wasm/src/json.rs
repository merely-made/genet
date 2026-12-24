use std::fmt::Display;

use crate::builtins::Role;
use crate::runtime::{Export, Import};
use crate::types::{ExternType, FuncType, GlobalType, Limits, MemoryType, TableType, ValType};

fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn field(out: &mut String, name: &str, value: impl Display) {
    if !out.ends_with(['{', '[']) {
        out.push(',');
    }
    out.push_str(&format!("\"{name}\":{value}"));
}

fn quoted(value: impl Display) -> String {
    format!("\"{value}\"")
}

fn types(types: &[ValType]) -> String {
    let names: Vec<String> = types.iter().map(quoted).collect();
    format!("[{}]", names.join(","))
}

fn limits(out: &mut String, limits: &Limits) {
    let count = |n: u64| {
        if limits.is64 {
            quoted(n)
        } else {
            n.to_string()
        }
    };
    field(out, "minimum", count(limits.minimum));
    if let Some(maximum) = limits.maximum {
        field(out, "maximum", count(maximum));
    }
}

fn address(out: &mut String, limits: &Limits) {
    field(
        out,
        "address",
        quoted(if limits.is64 { "i64" } else { "i32" }),
    );
}

fn func(out: &mut String, ty: &FuncType) {
    field(out, "parameters", types(&ty.params));
    field(out, "results", types(&ty.results));
}

pub fn signature(index: Option<u32>, ty: &FuncType) -> String {
    let mut out = String::from("{");
    match index {
        Some(index) => field(&mut out, "index", index),
        None => field(&mut out, "index", "null"),
    }
    func(&mut out, ty);
    out.push('}');
    out
}

pub fn memory(ty: &MemoryType) -> String {
    let mut out = String::from("{");
    limits(&mut out, &ty.limits);
    field(&mut out, "shared", ty.shared);
    address(&mut out, &ty.limits);
    out.push('}');
    out
}

pub fn table(ty: &TableType) -> String {
    let mut out = String::from("{");
    limits(&mut out, &ty.limits);
    field(&mut out, "element", quoted(ty.element));
    address(&mut out, &ty.limits);
    out.push('}');
    out
}

pub fn global(ty: &GlobalType) -> String {
    let mut out = String::from("{");
    field(&mut out, "mutable", ty.mutable);
    field(&mut out, "value", quoted(ty.content));
    out.push('}');
    out
}

pub fn tag(params: &[ValType]) -> String {
    format!("{{\"parameters\":{}}}", types(params))
}

fn described(ty: &ExternType) -> (&'static str, String) {
    match ty {
        ExternType::Func(ty) => {
            let mut out = String::from("{");
            func(&mut out, ty);
            out.push('}');
            ("function", out)
        },
        ExternType::Table(ty) => ("table", table(ty)),
        ExternType::Memory(ty) => ("memory", memory(ty)),
        ExternType::Global(ty) => ("global", global(ty)),
        ExternType::Tag(params) => ("tag", tag(params)),
    }
}

fn entry(out: &mut String, names: &[(&str, &str)], ty: &ExternType) {
    out.push_str(if out.ends_with('[') { "{" } else { ",{" });
    for (key, name) in names {
        let mut text = String::new();
        string(&mut text, name);
        field(out, key, text);
    }
    let (kind, ty) = described(ty);
    field(out, "kind", quoted(kind));
    field(out, "type", ty);
    out.push('}');
}

pub fn module(imports: &[Import], roles: &[Role], exports: &[Export]) -> String {
    let mut out = String::from("{\"imports\":[");
    for (import, role) in imports.iter().zip(roles) {
        let names = [
            ("module", &*import.module),
            ("name", &*import.name),
            ("role", role.name()),
        ];
        entry(&mut out, &names, &import.ty);
    }
    out.push_str("],\"exports\":[");
    for export in exports {
        entry(&mut out, &[("name", &export.name)], &export.ty);
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    use super::{memory, signature};
    use crate::types::{FuncType, Limits, MemoryType, RefType, ValType};

    #[test]
    fn descriptors_are_json() {
        let ty = FuncType {
            params: vec![ValType::I32, ValType::Ref(RefType::EXTERN)],
            results: Vec::new(),
        };
        assert_eq!(
            signature(Some(3), &ty),
            r#"{"index":3,"parameters":["i32","externref"],"results":[]}"#
        );
        let limits = Limits {
            minimum: 1,
            maximum: Some(4),
            is64: true,
        };
        assert_eq!(
            memory(&MemoryType {
                limits,
                shared: false
            }),
            r#"{"minimum":"1","maximum":"4","shared":false,"address":"i64"}"#
        );
    }
}
