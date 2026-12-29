use darling::util::Override;
use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident};
use syn::{Expr, Path, PathArguments, PathSegment};

use crate::optionize::args::DefaultArg;
use crate::optionize::common::{Bounded, Crate};
use crate::optionize::utils::{located_at, span};

/// Writes the paths of the traits that the types of a field have to implement.
///
/// Usually, this is just the path of the trait. If one of the types contains a lifetime, it is
/// the path of the copy of the trait in `__private::field`. The module `field` of the runtime
/// crate explains what the copies are for.
pub struct Traits {
    pub krate: Crate,
    /// The position of the field in the subject. The copies have it as a parameter, so that each
    /// field has its own bounds. If none of the types contains a lifetime, this is `None`, and
    /// the paths are those of the original traits.
    pub copy: Option<usize>,
    pub span: Span,
}

impl Traits {
    /// Returns the path to use for `Trait` in a bound: that of the copy if one of the types
    /// contains a lifetime, and otherwise `Trait` itself.
    ///
    /// The copy would work in any case, but the original is easier to understand in error
    /// messages and in the documentation of the user's crate.
    pub fn disambiguate(&self, Trait: Path) -> Path {
        let Some(index) = self.copy else {
            return Trait;
        };
        span!(self.span);
        let krate = located_at(&self.krate, self.span);
        let Some(PathSegment { ident, arguments }) = Trait.segments.last() else {
            return Trait;
        };
        let arguments = match arguments {
            PathArguments::AngleBracketed(arguments) => Some(&arguments.args),
            _ => None,
        };
        pq! { #krate::__private::field::#ident<#index, #arguments> }
    }

    /// Returns the path of the function `name` that `Type` has because it implements `Trait`,
    /// as in `<Child as Default>::default`.
    pub fn function(&self, Type: impl ToTokens, Trait: Path, name: &str) -> TokenStream {
        span!(self.span);
        let Trait = self.disambiguate(Trait);
        let name = format_ident!(
            "{}{name}",
            // The functions of the copies have a prefix.
            if self.copy.is_some() {
                "__optionize_"
            } else {
                ""
            },
            span = Span::mixed_site().located_at(self.span),
        );
        q! { <#Type as #Trait>::#name }
    }

    /// Returns the result of [`function`](Self::function), together with the bound `Type: Trait`
    /// that this function needs.
    ///
    /// The macro uses this where the user could have written a function in an option, which can
    /// have bounds as well.
    pub fn bounded_function(&self, Type: impl ToTokens, Trait: Path, name: &str) -> Bounded<Expr> {
        span!(self.span);
        let function = self.function(&Type, Trait.clone(), name);
        let Trait = self.disambiguate(Trait);
        Bounded {
            bounds: vec![pq! { #Type: #Trait }],
            code: pq! { #function },
        }
    }

    /// Returns the function that computes the default for a `Type`. This is the
    /// function in the option `default`, or `Default::default` if the option has no value.
    pub fn default(&self, Type: impl ToTokens, default: Override<DefaultArg>) -> Bounded<Expr> {
        span!(self.span);
        default.explicit().map_or_else(
            || {
                let Bounded { bounds, code } =
                    self.bounded_function(Type, pq! { ::core::default::Default }, "default");
                Bounded {
                    bounds,
                    code: pq! { |_| #code() },
                }
            },
            |DefaultArg(function)| function,
        )
    }
}
