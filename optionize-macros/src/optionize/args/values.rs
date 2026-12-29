use darling::FromMeta;
use proc_macro2::{Ident, Span, TokenStream};
use quote::ToTokens;
use std::ops::Deref;
use syn::parse::Parse;
use syn::spanned::Spanned;
use syn::{Expr, ExprLit, Lit, LitStr, Meta, Result};

use crate::optionize::common::{Bounded, pqs, reread};
use crate::optionize::utils::{format, replace_self};

/// The value of an option, with the span of its key. The key is `default` in `default = ...`,
/// and `marked` in `marked(...)`.
///
/// It is used for errors about the option as a whole. darling's `SpannedValue` has the span of
/// the value instead.
#[derive(Debug)]
pub struct KeyedValue<T> {
    value: T,
    span: Span,
}

impl<T> Deref for KeyedValue<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> KeyedValue<T> {
    pub fn span(&self) -> Span {
        self.span
    }

    pub fn into_inner(self) -> T {
        self.value
    }

    pub fn map<Mapped>(self, map: impl FnOnce(T) -> Mapped) -> KeyedValue<Mapped> {
        KeyedValue {
            value: map(self.value),
            span: self.span,
        }
    }
}

impl<T: FromMeta> FromMeta for KeyedValue<T> {
    fn from_meta(meta: &Meta) -> darling::Result<Self> {
        Ok(Self {
            value: T::from_meta(meta)?,
            span: meta.path().span(),
        })
    }
}

/// A type as the value of an option, written directly or as a string.
///
/// Rust only accepts an expression as the value of an option. Types such as `Vec<String>` or
/// `&'static str` are not valid expressions, so they have to be written as a string.
///
/// In a string, `{}` stands for the name of the annotated struct, and `Self` for its type.
/// [`format`](Self::format) inserts them. The string can only be parsed after that.
#[derive(Debug)]
pub enum TypeArg<Parsed> {
    Pattern(LitStr),
    Direct(Parsed),
}

impl<Parsed: Parse> FromMeta for TypeArg<Parsed> {
    fn from_expr(expr: &Expr) -> darling::Result<Self> {
        match expr {
            Expr::Lit(ExprLit {
                lit: Lit::Str(pattern),
                ..
            }) => Ok(Self::Pattern(pattern.clone())),
            Expr::Group(group) => Self::from_expr(&group.expr),
            _ => reread(expr).map(Self::Direct),
        }
    }
}

impl<Parsed: ToTokens> ToTokens for TypeArg<Parsed> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Self::Pattern(pattern) => pattern.to_tokens(tokens),
            Self::Direct(Type) => Type.to_tokens(tokens),
        }
    }
}

impl<Parsed: Parse + ToTokens> TypeArg<Parsed> {
    pub fn format(self, ident: &Ident, SelfType: &TokenStream) -> Result<Parsed> {
        match self {
            // `Self` has already been replaced in the struct, but not inside of strings.
            Self::Pattern(pattern) => replace_self(&format::<Parsed>(&pattern, ident)?, SelfType),
            Self::Direct(Type) => Ok(Type),
        }
    }

    /// Returns the type as it is written, for the options of fields. They do not support `{}`.
    pub fn parse(self) -> Result<Parsed> {
        match self {
            Self::Pattern(pattern) => pattern.parse(),
            Self::Direct(Type) => Ok(Type),
        }
    }
}

/// The function in `default(function)`, which computes the default from the object.
/// `default = value` is turned into the function `|_| value`.
#[derive(Debug)]
pub struct DefaultArg(pub Bounded<Expr>);

impl FromMeta for DefaultArg {
    fn from_meta(meta: &Meta) -> darling::Result<Self> {
        let mut function = Bounded::<Expr>::from_meta(meta)?;
        if let Meta::NameValue(_) = meta {
            let value = function.code;
            function.code = pqs! { value.span() => |_| #value };
        }
        Ok(Self(function))
    }
}
