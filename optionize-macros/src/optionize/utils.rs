use darling::{Error, Result};
use proc_macro2::Ident;
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::{Attribute, LitStr, Meta, Token};

pub(super) fn format<Parsed: syn::parse::Parse>(pattern: &LitStr, ident: &Ident) -> Result<Parsed> {
    let value = pattern.value().replace("{}", &ident.unraw().to_string());
    LitStr::new(&value, pattern.span())
        .parse()
        .map_err(Error::from)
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

macro_rules! span {
    ($span:expr) => {
        $crate::optionize::utils::span!(@impl $span, $)
    };

    (@impl $span:expr, $_:tt) => {
        #[allow(unused_macros)]
        macro_rules! q {
            ($_($_ tt:tt)*) => {
                $crate::optionize::common::qs! { $span => $_($_ tt)* }
            };
        }
        #[allow(unused_macros)]
        macro_rules! pq {
            ($_($_ tt:tt)*) => {
                $crate::optionize::common::pqs! { $span => $_($_ tt)* }
            };
        }
    };
}

pub(super) use span;
