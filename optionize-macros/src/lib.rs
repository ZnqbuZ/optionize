// A variable, a parameter, or a field that stands for a type or a trait is written like a type
// parameter, with a capital letter: `fn upgrade<#_Subject: #krate::Same<#Subject>>(self)`.
#![allow(non_snake_case)]

use proc_macro::TokenStream;

mod optionize;

#[proc_macro_attribute]
pub fn optionized(args: TokenStream, input: TokenStream) -> TokenStream {
    optionize::proc(args.into(), input.into()).into()
}

/// Generates nothing. Its only purpose is to declare the attribute `#[optionize(...)]`: the
/// struct keeps its attributes in the output of the macro, and the compiler rejects an
/// attribute that no derive on the struct declares.
#[doc(hidden)]
#[proc_macro_derive(Helper, attributes(optionize))]
pub fn helper(_: TokenStream) -> TokenStream {
    TokenStream::new()
}

/// The second step of `#[optionized]`, which gets rid of the `cfg` attributes on fields.
///
/// An attribute macro sees fields that are disabled by a `cfg`, but a derive does not, since
/// the compiler evaluates every `cfg` in its input. So `#[optionized]` puts three attributes on
/// the struct: `#[derive(Prepare)]`, `#[discard]`, and `#[expand]`. This derive outputs the
/// struct again, without the disabled fields, and with `#[expand]` as the only one of the
/// three. `#[discard]` then deletes the original struct, and `#[expand]` generates the code
/// from the new one.
///
/// This derive could also generate the code itself, since `#[discard]` deletes the original
/// struct in any case. `expand` only exists for the sake of error messages. If a bound of an
/// implementation is not satisfied, and a derive has generated the implementation, the compiler
/// suggests to write it by hand "to avoid undesired bounds". But the bounds are not undesired
/// here: they are what the fields need.
#[doc(hidden)]
#[proc_macro_derive(Prepare, attributes(optionize))]
pub fn prepare(input: TokenStream) -> TokenStream {
    optionize::prepare(input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Deletes the struct that it is on. The derive `Prepare` has already output the struct again.
#[doc(hidden)]
#[proc_macro_attribute]
pub fn discard(_: TokenStream, _: TokenStream) -> TokenStream {
    TokenStream::new()
}

/// The last step of `#[optionized]`, which generates the code. See `Prepare`.
#[doc(hidden)]
#[proc_macro_attribute]
pub fn expand(args: TokenStream, input: TokenStream) -> TokenStream {
    optionize::expand(args.into(), input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}
