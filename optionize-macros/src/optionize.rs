mod args;
mod common;
mod emit;
mod mapping;
mod utils;

use darling::FromMeta;
use darling::ast::NestedMeta;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Error, Result, parse2};

use args::OptionizedArgs;
use common::{Crate, Errors, read};
use mapping::Mapping;

/// The name of the runtime crate, and of the attribute that configures its macros.
const NAME: &str = "optionize";

pub fn proc(args: TokenStream, input: TokenStream) -> TokenStream {
    let mut errors = Errors::default();
    let krate = Crate::resolve(read::<OptionizedArgs>(args, &mut errors).krate);
    let error = errors.finish_with(()).err().map(Error::into_compile_error);
    quote! {
        #[derive(#krate::__private::Prepare)]
        #[#krate::__private::discard]
        #[#krate::__private::expand(crate = #krate)]
        #input
        #error
    }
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
    let krate =
        Crate::resolve(OptionizedArgs::from_list(&NestedMeta::parse_meta_list(args)?)?.krate);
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
