//! Helpers that have nothing to do with what the macros of this crate generate.
//!
//! `refield` has such a file as well. An item that is in both files has to be the same in both,
//! so change it in both. From the parent module, this file only uses `NAME`, the name of the
//! attribute that configures the macros. This is also the name of the runtime crate, for
//! [`Crate`].

use darling::FromMeta;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident};
use syn::ext::IdentExt;
use syn::{Attribute, Member, Path, parse_quote};

use super::NAME;

// `quote!` for generated code. If the compiler reports an error in this code, it points to
// `$span`.
//
// Only the location comes from `$span`. Otherwise, the compiler treats the tokens as written in
// this crate: it parses them in the edition of this crate and not in that of the user's crate,
// and lints can tell that the code is generated. Tokens that are inserted with `#` keep their
// own spans.
macro_rules! qs {
    ($span:expr => $($tt:tt)*) => {
        ::quote::quote_spanned! { ::proc_macro2::Span::mixed_site().located_at($span) => $($tt)* }
    };
}

pub(crate) use qs;

// `parse_quote!`, with the same spans as `qs!`.
macro_rules! pqs {
    ($span:expr => $($tt:tt)*) => {
        ::syn::parse_quote_spanned! { ::proc_macro2::Span::mixed_site().located_at($span) => $($tt)* }
    };
}

pub(crate) use pqs;

/// The path by which generated code refers to the runtime crate.
#[derive(Debug, Clone, FromMeta)]
pub struct Crate(Path);

impl Crate {
    /// Returns the path that the user has written as `crate = ...`. Without one, looks up the
    /// name of the runtime crate in the `Cargo.toml` of the crate that is being compiled. If it
    /// is not there, assumes the usual name.
    pub fn resolve(written: Option<Self>) -> Self {
        written.unwrap_or_else(|| match crate_name(NAME) {
            Ok(FoundCrate::Name(name)) => Self::named(&name),
            // The runtime crate and its doctests can use the usual name as well, because it
            // contains `extern crate self as ...`.
            Ok(FoundCrate::Itself) | Err(_) => Self::default(),
        })
    }

    fn named(name: &str) -> Self {
        let name = format_ident!("{}", name);
        Self(parse_quote! { ::#name })
    }
}

impl Default for Crate {
    fn default() -> Self {
        Self::named(NAME)
    }
}

impl ToTokens for Crate {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        self.0.to_tokens(tokens);
    }
}

/// Whether `attr` is the attribute that configures the macros of this crate.
pub fn is_own(attr: &Attribute) -> bool {
    attr.path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == NAME)
}

/// Adds `to_string` to types of syn that do not implement `Display`.
///
/// The text is used in messages and in generated names, so the `r#` of a raw identifier is left
/// out.
pub trait ToStringExt {
    fn to_string(&self) -> String;
}

impl ToStringExt for Member {
    fn to_string(&self) -> String {
        match self {
            Member::Named(ident) => ident.unraw().to_string(),
            Member::Unnamed(index) => index.index.to_string(),
        }
    }
}
