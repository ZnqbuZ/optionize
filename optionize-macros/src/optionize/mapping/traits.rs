use darling::util::Override;
use proc_macro2::{Ident, Span, TokenStream};
use quote::ToTokens;
use syn::{Expr, Path};

use crate::optionize::args::DefaultArg;
use crate::optionize::common::{Bounded, Crate};
use crate::optionize::utils::span;

/// Writes the paths of the functions that the types of a field have because they implement a
/// trait.
pub struct Traits {
    pub krate: Crate,
    /// The position of the field in the subject. The copies of the traits in
    /// `__private::field` have it as a parameter, so that each field has its own bounds. The
    /// module `field` of the runtime crate explains what they are for.
    pub index: usize,
    pub span: Span,
}

impl Traits {
    /// Returns the path of the function `name` that `Type` has because it implements `Trait`,
    /// as in `<Child as Default>::default`.
    pub fn function(&self, Type: impl ToTokens, Trait: Path, name: &str) -> TokenStream {
        span!(self.span);
        let name = Ident::new(name, Span::mixed_site().located_at(self.span));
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
