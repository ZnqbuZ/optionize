use proc_macro2::{Ident, Span, TokenStream, TokenTree};
use quote::ToTokens;
use syn::ext::IdentExt;
use syn::parse::Parse;
use syn::punctuated::Punctuated;
use syn::{Attribute, LitStr, Meta, Result, Token};

// Defines the macros `q!` and `pq!` for the rest of the block. They are `qs!` and `pqs!` with
// the span `$span`.
//
// The inner macros have to contain a `$`, which a `macro_rules!` can only output if it gets it
// as an argument. This is what `$_` is for.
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

/// Replaces each `{}` in `pattern` by `ident`, and parses the result.
pub fn format<Parsed: Parse>(pattern: &LitStr, ident: &Ident) -> Result<Parsed> {
    LitStr::new(
        &pattern.value().replace("{}", &ident.unraw().to_string()),
        pattern.span(),
    )
    .parse()
}

/// Moves `tokens` to the location of `span`, so that errors in them point there.
pub fn located_at(tokens: impl ToTokens, span: Span) -> TokenStream {
    tokens
        .to_token_stream()
        .into_iter()
        .map(|mut token| {
            token.set_span(token.span().located_at(span));
            token
        })
        .collect()
}

/// Generates a call of `function`, which the user has written in an option, with `argument`.
///
/// The generated code first assigns the function to a variable of the type `Signature`, a
/// function pointer. This works for closures and for paths. It also tells the compiler the
/// parameter types of a closure, which the user can thus omit.
pub fn call(
    span: Span,
    function: impl ToTokens,
    Signature: TokenStream,
    argument: TokenStream,
) -> TokenStream {
    span!(span);
    q! {
        {
            let function: #Signature = #function;
            function(#argument)
        }
    }
}

/// Returns whether `wanted` is true for any of the `tokens`, including those inside of groups.
pub fn contains(tokens: TokenStream, wanted: fn(&TokenTree) -> bool) -> bool {
    tokens.into_iter().any(|token| match &token {
        TokenTree::Group(group) => contains(group.stream(), wanted),
        token => wanted(token),
    })
}

/// Returns whether `token` is the `'` at the beginning of a lifetime.
pub fn is_lifetime(token: &TokenTree) -> bool {
    matches!(token, TokenTree::Punct(punct) if punct.as_char() == '\'')
}

/// Returns whether `attr` is `#[deprecated]`, `#[allow(deprecated)]`, or
/// `#[expect(deprecated)]`.
pub fn is_deprecated(attr: &Attribute) -> bool {
    let path = attr.path();
    path.segments
        .last()
        .is_some_and(|segment| segment.ident == "deprecated")
        || ((path.is_ident("allow") || path.is_ident("expect"))
            && attr
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|lints| lints.iter().any(|lint| lint.path().is_ident("deprecated"))))
}
