//! A derive macro: `#[derive(Describe)]` gives the type
//! `fn describe() -> &'static str`, naming it and its fields.

use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, parse_macro_input};

#[proc_macro_derive(Describe)]
pub fn derive_describe(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let fields: Vec<String> = match &input.data {
        Data::Struct(s) => match &s.fields {
            Fields::Named(f) => f.named.iter().filter_map(|f| f.ident.as_ref().map(|i| i.to_string())).collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let text = if fields.is_empty() { name.to_string() } else { format!("{name} {{ {} }}", fields.join(", ")) };
    let (imp, ty, wh) = input.generics.split_for_impl();
    quote! {
        impl #imp #name #ty #wh {
            pub fn describe() -> &'static str {
                #text
            }
        }
    }
    .into()
}
