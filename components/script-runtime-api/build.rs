// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Generate worker-only postcard representations for the dependency-free
//! WebGL API. All variants and fields come from the actual shared crate.

use std::collections::HashSet;
use std::path::PathBuf;

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Fields, GenericArgument, Item, PathArguments, Type, Visibility};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let declarations = webgl_api::WIRE_DECLARATIONS
        .iter()
        .flat_map(|source| syn::parse_file(source).expect("WebGL declarations").items)
        .filter(|item| match item {
            Item::Enum(item) => matches!(item.vis, Visibility::Public(_)),
            Item::Struct(item) => matches!(item.vis, Visibility::Public(_)),
            _ => false,
        })
        .collect::<Vec<_>>();
    let names = declarations
        .iter()
        .map(|item| match item {
            Item::Enum(item) => item.ident.to_string(),
            Item::Struct(item) => item.ident.to_string(),
            _ => unreachable!(),
        })
        .collect::<HashSet<_>>();
    let declarations = declarations.iter().map(|item| transport_type(item, &names));
    let codec = quote! { #(#declarations)* };
    let path = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    std::fs::write(path.join("worker_webgl_types.rs"), codec.to_string())
        .expect("write WebGL codec");
}

fn transport_type(item: &Item, names: &HashSet<String>) -> TokenStream {
    let (name, generics, definition, to_wire, from_wire) = match item {
        Item::Enum(item) => {
            let name = &item.ident;
            let generics = &item.generics;
            let definition = item.variants.iter().map(|variant| {
                let ident = &variant.ident;
                let fields = &variant.fields;
                assert!(
                    variant.discriminant.is_none(),
                    "wire declaration uses ordinal tags"
                );
                quote!(#ident #fields)
            });
            let rust = item.variants.iter().map(|variant| {
                let ident = &variant.ident;
                translate(
                    quote!(webgl_api::#name::#ident),
                    quote!(Self::#ident),
                    &variant.fields,
                    names,
                )
            });
            let wire = item.variants.iter().map(|variant| {
                let ident = &variant.ident;
                translate(
                    quote!(#name::#ident),
                    quote!(Self::#ident),
                    &variant.fields,
                    names,
                )
            });
            (
                name,
                generics,
                quote!(pub(super) enum #name #generics { #(#definition,)* }),
                quote!(match value { #(#rust,)* }),
                quote!(match value { #(#wire,)* }),
            )
        },
        Item::Struct(item) => {
            let name = &item.ident;
            let generics = &item.generics;
            let fields = &item.fields;
            let semicolon = &item.semi_token;
            let rust = translate(quote!(webgl_api::#name), quote!(Self), fields, names);
            let wire = translate(quote!(#name), quote!(Self), fields, names);
            (
                name,
                generics,
                quote!(pub(super) struct #name #generics #fields #semicolon),
                quote!(match value { #rust }),
                quote!(match value { #wire }),
            )
        },
        _ => unreachable!(),
    };
    let (impl_generics, args, where_clause) = generics.split_for_impl();
    quote! {
        #[derive(serde::Serialize, serde::Deserialize)]
        #definition
        impl #impl_generics From<webgl_api::#name #args> for #name #args #where_clause {
            fn from(value: webgl_api::#name #args) -> Self { #to_wire }
        }
        impl #impl_generics From<#name #args> for webgl_api::#name #args #where_clause {
            fn from(value: #name #args) -> Self { #from_wire }
        }
    }
}

fn translate(
    from: TokenStream,
    to: TokenStream,
    fields: &Fields,
    names: &HashSet<String>,
) -> TokenStream {
    let binding = fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            field
                .ident
                .clone()
                .unwrap_or_else(|| format_ident!("field_{i}"))
        })
        .collect::<Vec<_>>();
    let values = fields
        .iter()
        .zip(&binding)
        .map(|(field, ident)| translate_value(&field.ty, quote!(#ident), names));
    match fields {
        Fields::Named(_) => quote!(#from { #(#binding,)* } => #to { #(#binding: #values,)* }),
        Fields::Unnamed(_) => quote!(#from(#(#binding,)*) => #to(#(#values,)*)),
        Fields::Unit => quote!(#from => #to),
    }
}

fn translate_value(ty: &Type, value: TokenStream, names: &HashSet<String>) -> TokenStream {
    let Type::Path(path) = ty else { return value };
    let Some(last) = path.path.segments.last() else {
        return value;
    };
    if names.contains(&last.ident.to_string()) {
        return quote!(#value.into());
    }
    if let PathArguments::AngleBracketed(args) = &last.arguments {
        if let Some(GenericArgument::Type(inner)) = args.args.first() {
            let item = quote!(element);
            let mapped = translate_value(inner, item.clone(), names);
            if item.to_string() != mapped.to_string() {
                return match last.ident.to_string().as_str() {
                    "Option" => quote!(#value.map(|element| #mapped)),
                    "Vec" => quote!(#value.into_iter().map(|element| #mapped).collect()),
                    _ => panic!("unsupported WebGL wire container {}", last.ident),
                };
            }
        }
    }
    value
}
