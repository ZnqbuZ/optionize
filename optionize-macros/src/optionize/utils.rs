use darling::{Error, Result};
use proc_macro2::Ident;
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::{Attribute, LitStr, Member, Meta, Token};

pub(super) fn format<Parsed: syn::parse::Parse>(pattern: &LitStr, ident: &Ident) -> Result<Parsed> {
    let value = pattern.value().replace("{}", &ident.unraw().to_string());
    LitStr::new(&value, pattern.span())
        .parse()
        .map_err(Error::from)
}

pub(super) fn is_optionize(attr: &Attribute) -> bool {
    attr.path()
        .segments
        .last()
        .is_some_and(|s| s.ident == "optionize")
}

/// Whether an attribute deprecates its item, or allows or expects the
/// `deprecated` lint on it.
pub(super) fn is_deprecated(attr: &Attribute) -> bool {
    let path = attr.path();
    path.segments
        .last()
        .is_some_and(|s| s.ident == "deprecated")
        || ((path.is_ident("allow") || path.is_ident("expect"))
            && attr
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|lints| lints.iter().any(|lint| lint.path().is_ident("deprecated"))))
}

pub(super) fn name(member: &Member) -> String {
    match member {
        Member::Named(ident) => ident.unraw().to_string(),
        Member::Unnamed(index) => index.index.to_string(),
    }
}

// Tokens written by this macro only borrow the location of `$span`, so
// diagnostics still point at the user's code. They keep the macro's context:
// they follow this crate's edition whatever the caller's is, and lints treat
// them as generated code. Interpolated user tokens keep their own spans.
macro_rules! qs {
    ($span:expr => $($tt:tt)*) => {
        ::quote::quote_spanned! { ::proc_macro2::Span::mixed_site().located_at($span) => $($tt)* }
    };
}

macro_rules! pqs {
    ($span:expr => $($tt:tt)*) => {
        ::syn::parse_quote_spanned! { ::proc_macro2::Span::mixed_site().located_at($span) => $($tt)* }
    };
}

macro_rules! span {
    ($span:expr) => {
        $crate::optionize::utils::span!(@impl $span, $)
    };

    (@impl $span:expr, $_:tt) => {
        #[allow(unused_macros)]
        macro_rules! q {
            ($_($_ tt:tt)*) => {
                $crate::optionize::utils::qs! { $span => $_($_ tt)* }
            };
        }
        #[allow(unused_macros)]
        macro_rules! pq {
            ($_($_ tt:tt)*) => {
                $crate::optionize::utils::pqs! { $span => $_($_ tt)* }
            };
        }
    };
}

pub(super) use {pqs, qs, span};
