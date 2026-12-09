mod args;
mod attrs;
mod emit;
mod field;
mod mapping;
mod utils;

use darling::FromMeta;
use darling::Result;
use darling::ast::NestedMeta;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, parse2};

use args::{Crate, OptionizedArgs};
use mapping::Mapping;
use utils::is_optionize;

fn parse(krate: Crate, input: TokenStream) -> Result<TokenStream> {
    let mapping = Mapping::new(krate, input)?;
    Ok(mapping.wrap(emit::impls(&mapping)))
}

pub fn proc(args: TokenStream, input: &TokenStream) -> Result<TokenStream> {
    let args = OptionizedArgs::from_list(&NestedMeta::parse_meta_list(args)?)?;
    let krate = args.krate.unwrap_or_else(Crate::infer);
    Ok(quote! {
        #[derive(#krate::__private::Prepare)]
        #[#krate::__private::discard]
        #[#krate::__private::expand(crate = #krate)]
        #input
    })
}

/// Remove every `#[optionize(...)]` attribute from the struct and its fields,
/// so rejected macro arguments are the only error reported.
pub fn strip(input: &TokenStream) -> TokenStream {
    let Ok(mut input) = parse2::<DeriveInput>(input.clone()) else {
        return input.clone();
    };
    input.attrs.retain(|attr| !is_optionize(attr));
    if let Data::Struct(data) = &mut input.data {
        for field in data.fields.iter_mut() {
            field.attrs.retain(|attr| !is_optionize(attr));
        }
    }
    quote! { #input }
}

pub fn expand(args: TokenStream, input: &TokenStream) -> Result<TokenStream> {
    let args = OptionizedArgs::from_list(&NestedMeta::parse_meta_list(args)?)?;
    let krate = args.krate.unwrap_or_else(Crate::infer);
    Ok(parse(krate.clone(), input.clone()).unwrap_or_else(|error| {
        let error = error.write_errors();
        quote! {
            #[derive(#krate::__private::Optionize)]
            #input
            #error
        }
    }))
}

#[cfg(test)]
mod tests;
