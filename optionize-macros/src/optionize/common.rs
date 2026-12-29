//! Helpers that have nothing to do with what the macros of this crate generate.
//!
//! `refield` has such a file as well. An item that is in both files has to be the same in both,
//! so change it in both. From the parent module, this file only uses `NAME`, the name of the
//! attribute that configures the macros. This is also the name of the runtime crate, for
//! [`Crate`].

use darling::FromMeta;
use darling::ast::NestedMeta;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};
use std::slice;
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::{
    Attribute, Error, Expr, Member, Meta, MetaList, Path, Result, Token, WherePredicate,
    parse_quote, parse2,
};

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

/// Collects errors, so that the user sees all of them at once.
///
/// darling has an `Accumulator` for this, but only for its own errors. If an error of syn is
/// converted into one of those, it loses the end of its span and every message except the
/// first.
#[derive(Default)]
pub struct Errors(Option<Error>);

impl Errors {
    pub fn push(&mut self, error: impl Into<Error>) {
        let error = error.into();
        match &mut self.0 {
            Some(errors) => errors.combine(error),
            None => self.0 = Some(error),
        }
    }

    /// Returns the value of `result`. If it is an error, adds that to the others and returns
    /// `None`.
    pub fn handle<T>(&mut self, result: std::result::Result<T, impl Into<Error>>) -> Option<T> {
        result.map_err(|error| self.push(error)).ok()
    }

    /// Returns `value`, or all collected errors if there are any.
    pub fn finish_with<T>(self, value: T) -> Result<T> {
        match self.0 {
            Some(errors) => Err(errors),
            None => Ok(value),
        }
    }
}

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

/// Parses `expr` again, as a `Parsed`.
///
/// darling provides the value of an option as an expression, even if it is meant to be
/// something else, such as a type.
pub fn reread<Parsed: Parse>(expr: &Expr) -> darling::Result<Parsed> {
    match expr {
        // If the value comes from a fragment of a `macro_rules!`, such as `$ty:ty`, it is in a
        // group without visible delimiters.
        Expr::Group(group) => reread(&group.expr),
        _ => Ok(parse2(expr.to_token_stream())?),
    }
}

/// Code that the user writes in an option, together with the bounds that this code needs, as in
/// `where T: Display |value| value.to_string()`. The bounds are optional.
#[derive(Debug)]
pub struct Bounded<Code> {
    pub bounds: Vec<WherePredicate>,
    pub code: Code,
}

impl<Code: Parse> Parse for Bounded<Code> {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let mut bounds = Vec::new();
        if input.parse::<Option<Token![where]>>()?.is_some() {
            // There is no token between the bounds and the code. So read bounds for as long as
            // the input can be parsed as one. What follows is the code.
            while input.fork().parse::<WherePredicate>().is_ok() {
                bounds.push(input.parse()?);
                if input.parse::<Option<Token![,]>>()?.is_none() {
                    break;
                }
            }
        }
        let code = input.parse()?;
        // The code may end in a comma, which is usual if it is on a line of its own.
        input.parse::<Option<Token![,]>>()?;
        Ok(Self { bounds, code })
    }
}

/// Accepts `key = code` and `key(code)`. Only the second form can have bounds, as in
/// `key(where T: Trait code)`.
impl<Code: Parse + From<Expr>> FromMeta for Bounded<Code> {
    fn from_meta(meta: &Meta) -> darling::Result<Self> {
        match meta {
            Meta::List(list) => Ok(list.parse_args()?),
            Meta::NameValue(value) => Ok(Self {
                bounds: Vec::new(),
                code: value.value.clone().into(),
            }),
            Meta::Path(_) => Err(darling::Error::unsupported_format("word")),
        }
        .map_err(|error: darling::Error| error.with_span(meta))
    }
}

/// Parses the arguments of an attribute macro.
///
/// If an argument is invalid, its error is added to `errors`, and the other arguments still
/// apply. If they were ignored as well, the generated code would not be what the user expects,
/// and cause more errors that have nothing to do with the actual mistake.
pub fn read<Args: FromMeta + Default>(args: TokenStream, errors: &mut Errors) -> Args {
    let mut metas = errors
        .handle(NestedMeta::parse_meta_list(args))
        .unwrap_or_default();
    errors.handle(Args::from_list(&metas)).unwrap_or_else(|| {
        metas.retain(|meta| Args::from_list(slice::from_ref(meta)).is_ok());
        Args::from_list(&metas).unwrap_or_default()
    })
}

/// Whether `attr` is the attribute that configures the macros of this crate.
pub fn is_own(attr: &Attribute) -> bool {
    attr.path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == NAME)
}

/// Returns the attributes among `attrs` that set lint levels, such as `#[allow(...)]`, for use
/// on the code that is generated for the item with these attributes. The built-in derives copy
/// them as well.
///
/// Two of them are changed:
///
/// - `expect` becomes `allow`. The compiler warns if an expected lint does not occur. It occurs
///   in the item, but not necessarily in the generated code.
/// - `forbid` becomes `deny`. With `forbid`, each `allow` in the generated code would be an
///   error.
pub fn lints(attrs: &[Attribute]) -> impl Iterator<Item = TokenStream> + '_ {
    attrs.iter().filter_map(|attr| {
        let Meta::List(MetaList { path, tokens, .. }) = &attr.meta else {
            return None;
        };
        match &*path.get_ident()?.to_string() {
            "allow" | "warn" | "deny" => Some(quote! { #attr }),
            "expect" => Some(quote! { #[allow(#tokens)] }),
            "forbid" => Some(quote! { #[deny(#tokens)] }),
            _ => None,
        }
    })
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
