mod args;
mod common;
mod emit;
mod mapping;
mod utils;

use darling::FromMeta;
use darling::ast::NestedMeta;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Result, parse2};

use args::OptionizedArgs;
use common::{Crate, is_own};
use mapping::Mapping;

/// The name of the runtime crate, and of the attribute that configures its macros.
const NAME: &str = "optionize";

pub fn proc(args: TokenStream, input: TokenStream) -> TokenStream {
    let krate = match read(args) {
        Ok(krate) => krate,
        Err(error) => {
            let (input, error) = (strip(input), error.into_compile_error());
            return quote! { #input #error };
        }
    };
    quote! {
        #[derive(#krate::__private::Prepare)]
        #[#krate::__private::discard]
        #[#krate::__private::expand(crate = #krate)]
        #input
    }
}

/// Returns the path of the runtime crate, which is the only argument of the macro.
fn read(args: TokenStream) -> Result<Crate> {
    let OptionizedArgs { krate } = OptionizedArgs::from_list(&NestedMeta::parse_meta_list(args)?)?;
    Ok(Crate::resolve(krate))
}

/// Returns the struct without its attributes `#[optionize(...)]`. If the arguments of the macro
/// are invalid, nothing declares this attribute, and it would cause further errors.
fn strip(input: TokenStream) -> TokenStream {
    let Ok(mut input) = parse2::<DeriveInput>(input.clone()) else {
        return input;
    };
    input.attrs.retain(|attr| !is_own(attr));
    if let Data::Struct(data) = &mut input.data {
        for field in &mut data.fields {
            field.attrs.retain(|attr| !is_own(attr));
        }
    }
    quote! { #input }
}

/// Returns the struct without the attribute `discard`, which would delete it. `proc` has added
/// this attribute.
pub fn prepare(input: TokenStream) -> Result<TokenStream> {
    let mut input = parse2::<DeriveInput>(input)?;
    let discard = input.attrs.remove(0);
    debug_assert!(
        discard
            .path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "discard")
    );
    Ok(quote! { #input })
}

pub fn expand(args: TokenStream, input: TokenStream) -> Result<TokenStream> {
    let krate = read(args)?;
    Ok(match Mapping::new(&krate, input.clone()) {
        Ok(mapping) => mapping.emit(),
        Err(error) => {
            let error = error.into_compile_error();
            quote! {
                #[derive(#krate::__private::Helper)]
                #input
                #error
            }
        }
    })
}

#[cfg(test)]
mod tests;
