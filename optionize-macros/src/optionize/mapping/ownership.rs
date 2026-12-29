use proc_macro2::{Span, TokenStream};
use quote::ToTokens;
use syn::Lifetime;
use syn::spanned::Spanned;

use crate::optionize::utils::span;

/// Whether patching and upgrading take the object by value or by reference.
pub enum Ownership {
    Owned,
    /// They take it as `&'lifetime Object`. `declared` is true if the lifetime is a parameter
    /// of the struct. The subject can then contain it, and borrow from the object.
    Borrowed {
        lifetime: Lifetime,
        declared: bool,
    },
}

impl Ownership {
    /// Returns what patching and upgrading get instead of `Type`, which is the object or the
    /// type of a field in it. This is `&'lifetime Type` if the object is borrowed, and
    /// otherwise `Type` itself.
    pub fn apply_to_type(&self, Type: &impl ToTokens) -> TokenStream {
        // Use the span of the type, so that errors point to where the user has written it.
        span!(Type.span());
        match self {
            Self::Owned => q! { #Type },
            Self::Borrowed { lifetime, .. } => q! { &#lifetime #Type },
        }
    }

    /// Returns the `&` that patching and upgrading put in front of a value of the object, or
    /// nothing if they take it by value.
    pub fn borrow(&self, span: Span) -> TokenStream {
        span!(span);
        match self {
            Self::Owned => TokenStream::new(),
            Self::Borrowed { .. } => q! { & },
        }
    }

    /// Returns the argument for a default function, which takes an `&Object`. This is `&self`,
    /// or `self` if the object is borrowed, because `self` is a reference then.
    pub fn self_ref(&self, span: Span) -> TokenStream {
        span!(span);
        match self {
            Self::Owned => q! { &self },
            Self::Borrowed { .. } => q! { self },
        }
    }
}
