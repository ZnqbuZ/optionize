use darling::util::{Flag, Override};
use darling::{Error, FromAttributes, FromMeta, Result};
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident};
use std::ops::Deref;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    Expr, ExprClosure, ExprLit, ExprPath, Lifetime, Lit, LitStr, Meta, Path, Token, Type, TypePath,
    parse_quote, parse2,
};

use super::attrs::Attributes;
use super::utils::format;

#[derive(Debug, Clone, FromMeta)]
#[darling(default)]
pub(super) struct Crate(Path);

impl Crate {
    pub(super) fn infer() -> Self {
        match crate_name("optionize") {
            Ok(FoundCrate::Name(name)) => {
                let name = format_ident!("{}", name);
                Self(parse_quote! { ::#name })
            }
            _ => Default::default(),
        }
    }
}

impl Default for Crate {
    fn default() -> Self {
        Self(parse_quote! { ::optionize })
    }
}

impl ToTokens for Crate {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        self.0.to_tokens(tokens);
    }
}

/// A value with the span of the key that introduced it: `default` in
/// `default = ...`, or `marked` in `marked(...)`.
///
/// darling's `SpannedValue` spans the value or the list contents instead, so
/// errors about the whole option would point inside it.
#[derive(Debug)]
pub(super) struct Keyed<T> {
    value: T,
    span: Span,
}

impl<T> Deref for Keyed<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> Keyed<T> {
    pub(super) fn span(&self) -> Span {
        self.span
    }

    pub(super) fn into_inner(self) -> T {
        self.value
    }
}

impl<T: FromMeta> FromMeta for Keyed<T> {
    fn from_meta(meta: &Meta) -> Result<Self> {
        Ok(Self {
            value: T::from_meta(meta)?,
            span: meta.path().span(),
        })
    }
}

#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub(super) struct OptionizedArgs {
    #[darling(rename = "crate")]
    pub(super) krate: Option<Crate>,
}

#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub(super) struct GeneralArgs {
    pub(super) name: Option<LitStr>,
    #[darling(flatten)]
    pub(super) attrs: Attributes,
}

impl GeneralArgs {
    fn is_some(&self) -> bool {
        self.name.is_some() || self.attrs.span().is_some()
    }
}

#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub(super) struct MarkedArgs {
    pub(super) name: Option<Ident>,
    #[darling(flatten)]
    pub(super) attrs: Attributes,
}

#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub(super) struct PartialArgs {
    pub(super) upgradable: Flag,
    pub(super) marked: Option<Keyed<Override<MarkedArgs>>>,
}

/// A type written directly or as a string, read with the `Parsed` grammar.
#[derive(Debug)]
pub(super) enum TypeArg<Parsed = TypePath> {
    Str(LitStr),
    Direct(Parsed),
}

impl<Parsed: Parse> FromMeta for TypeArg<Parsed> {
    fn from_expr(expr: &Expr) -> Result<Self> {
        match expr {
            Expr::Lit(ExprLit {
                lit: Lit::Str(value),
                ..
            }) => Ok(Self::Str(value.clone())),
            Expr::Group(group) => Self::from_expr(&group.expr),
            // Attribute values parse as expressions; read their tokens again
            // with the grammar this argument expects.
            _ => parse2(expr.to_token_stream())
                .map(Self::Direct)
                .map_err(Error::from),
        }
    }
}

impl<Parsed: ToTokens> ToTokens for TypeArg<Parsed> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Self::Str(value) => value.to_tokens(tokens),
            Self::Direct(parsed) => parsed.to_tokens(tokens),
        }
    }
}

impl<Parsed: Parse> TypeArg<Parsed> {
    pub(super) fn parse(self) -> Result<Parsed> {
        match self {
            Self::Str(value) => value.parse().map_err(Error::from),
            Self::Direct(parsed) => Ok(parsed),
        }
    }

    pub(super) fn format(self, ident: &Ident) -> Result<Parsed> {
        match self {
            Self::Str(pattern) => format(&pattern, ident),
            Self::Direct(parsed) => Ok(parsed),
        }
    }
}

/// A `T` that may be borrowed: `T`, `&T`, or `&'lifetime T`. A borrowed object
/// implements the conversion traits on `&Object` instead of `Object`.
#[derive(Debug)]
pub(super) struct Borrowed<T> {
    /// The `&` and the lifetime written after it, if any.
    pub(super) borrow: Option<(syn::token::And, Option<Lifetime>)>,
    pub(super) inner: T,
}

impl<T: Parse> Parse for Borrowed<T> {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let borrow = if let Some(and) = input.parse::<Option<Token![&]>>()? {
            if let Some(mutable) = input.parse::<Option<Token![mut]>>()? {
                return Err(syn::Error::new(
                    mutable.span,
                    "a borrowed object cannot be mutable",
                ));
            }
            Some((and, input.parse()?))
        } else {
            None
        };
        Ok(Self {
            borrow,
            inner: input.parse()?,
        })
    }
}

impl<T: ToTokens> ToTokens for Borrowed<T> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        if let Some((and, lifetime)) = &self.borrow {
            and.to_tokens(tokens);
            lifetime.to_tokens(tokens);
        }
        self.inner.to_tokens(tokens);
    }
}

/// A function written after `from`, `into`, `try_from`, `try_into`, or `default`.
///
/// Only two shapes are accepted, and the leading token decides which one: a
/// closure with exactly one parameter or a function path. Any other expression
/// is a syntax error at the point where the value starts, which keeps closure
/// modifiers (`async`, `move`, `const`, `for<...>`) out of the grammar rather
/// than giving each one a diagnostic.
#[derive(Debug)]
pub(super) enum FunctionArg {
    /// A non-capturing closure, coerced to a function pointer.
    Closure(ExprClosure),
    /// A function called through a function pointer.
    Function(ExprPath),
}

impl Parse for FunctionArg {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if !input.peek(Token![|]) {
            return Ok(Self::Function(input.parse()?));
        }
        let closure = input.parse::<ExprClosure>()?;
        if closure.inputs.len() != 1 {
            // With at least one parameter the diagnostic points at the
            // parameter list; `|| ...` has none, so the closure itself is
            // highlighted.
            let span = if closure.inputs.is_empty() {
                closure.span()
            } else {
                closure.inputs.span()
            };
            return Err(syn::Error::new(
                span,
                "closure must take exactly one parameter",
            ));
        }
        Ok(Self::Closure(closure))
    }
}

impl FromMeta for FunctionArg {
    fn from_expr(expr: &Expr) -> Result<Self> {
        match expr {
            // The contents of a string must satisfy the same grammar.
            Expr::Lit(ExprLit {
                lit: Lit::Str(value),
                ..
            }) => Ok(value.parse()?),
            // Invisible groups appear when the attribute is forwarded through
            // a `macro_rules!` fragment.
            Expr::Group(group) => Self::from_expr(&group.expr),
            _ => Ok(parse2(expr.to_token_stream())?),
        }
    }
}

impl ToTokens for FunctionArg {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Self::Closure(closure) => closure.to_tokens(tokens),
            Self::Function(path) => path.to_tokens(tokens),
        }
    }
}

#[derive(Debug, Default, FromAttributes)]
#[darling(default, attributes(optionize), and_then = "Self::finalize")]
pub(super) struct StructArgs {
    #[darling(flatten)]
    pub(super) general: GeneralArgs,
    pub(super) partial: Option<Keyed<Override<PartialArgs>>>,
    pub(super) object: Option<TypeArg<Borrowed<TypePath>>>,
    pub(super) subject: Option<TypeArg>,
    pub(super) default: Option<Keyed<Override<FunctionArg>>>,
}

impl StructArgs {
    fn finalize(self) -> Result<Self> {
        let mut errors = Error::accumulator();

        if let (Some(subject), Some(object)) = (&self.subject, &self.object) {
            let span = subject.span();
            let span = span.join(object.span()).unwrap_or(span);
            errors
                .push(Error::custom("`subject` and `object` cannot be combined").with_span(&span));
        }

        if self.object.is_some() || self.subject.is_some() {
            if let Some(name) = &self.general.name {
                errors.push(
                    Error::custom("`name` cannot be used when `object` or `subject` is specified")
                        .with_span(name),
                );
            }

            if let Some(span) = self.general.attrs.span() {
                errors.push(
                    Error::custom("`attrs` cannot be used when `object` or `subject` is specified")
                        .with_span(&span),
                );
            }
        }

        if self.object.is_some()
            && let Some(partial) = &self.partial
            && let Override::Explicit(partial) = &**partial
            && let Some(marked) = &partial.marked
        {
            errors.push(
                Error::custom("`marked` cannot be used when `object` is specified")
                    .with_span(&marked.span()),
            );
        }

        if let Some(default) = &self.default
            && let Some(partial) = &self.partial
            && !matches!(&**partial, Override::Explicit(partial) if partial.upgradable.is_present())
        {
            errors.push(
                Error::custom("`default` requires `upgradable` when `partial` is specified")
                    .with_span(&default.span()),
            );
        }

        errors.finish_with(self)
    }
}

/// The functions that convert a field with `as`, relative to the annotated
/// field: `from` converts the `as` type into the field's type, and `into`
/// converts the field's type into the `as` type. The `try_` variants may fail;
/// without a function, they use `TryFrom` on the field's type.
#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub(super) struct WithArgs {
    pub(super) from: Option<FunctionArg>,
    pub(super) into: Option<FunctionArg>,
    pub(super) try_from: Option<Keyed<Override<FunctionArg>>>,
    pub(super) try_into: Option<Keyed<Override<FunctionArg>>>,
}

#[derive(Debug, Default, FromAttributes)]
#[darling(default, attributes(optionize), and_then = "Self::finalize")]
pub(super) struct FieldArgs {
    #[darling(flatten)]
    pub(super) general: GeneralArgs,
    pub(super) flatten: Flag,
    pub(super) nest: Option<TypeArg>,
    #[darling(rename = "as")]
    pub(super) r#as: Option<TypeArg<Type>>,
    pub(super) with: Option<Keyed<WithArgs>>,
    pub(super) skip: Flag,
    pub(super) default: Option<Keyed<Override<FunctionArg>>>,
}

impl FieldArgs {
    fn finalize(self) -> Result<Self> {
        if self.skip.is_present()
            && (self.general.is_some()
                || self.flatten.is_present()
                || self.nest.is_some()
                || self.r#as.is_some()
                || self.with.is_some())
        {
            // The other options are moot for a skipped field, so their
            // combinations are not checked.
            return Err(Error::custom("`skip` can only be combined with `default`")
                .with_span(&self.skip.span()));
        }

        let mut errors = Error::accumulator();

        if self.flatten.is_present()
            && let Some(default) = &self.default
        {
            errors.push(
                Error::custom("`default` cannot be used with `flatten`").with_span(&default.span()),
            );
        }

        if let Some(convert) = &self.r#as
            && self.nest.is_some()
        {
            errors
                .push(Error::custom("`as` cannot be used with `nest`").with_span(&convert.span()));
        }

        if let Some(with) = &self.with {
            if self.r#as.is_none() {
                errors.push(Error::custom("`with` requires `as`").with_span(&with.span()));
            }
            if with.from.is_none()
                && with.into.is_none()
                && with.try_from.is_none()
                && with.try_into.is_none()
            {
                errors.push(
                    Error::custom("`with` requires `from`, `into`, `try_from`, or `try_into`")
                        .with_span(&with.span()),
                );
            }
            for (fallible, plain, keyed, conflicts) in [
                ("try_from", "from", &with.try_from, with.from.is_some()),
                ("try_into", "into", &with.try_into, with.into.is_some()),
            ] {
                if let (Some(keyed), true) = (keyed, conflicts) {
                    errors.push(
                        Error::custom(format!("`{fallible}` cannot be combined with `{plain}`"))
                            .with_span(&keyed.span()),
                    );
                }
            }
        }

        errors.finish_with(self)
    }
}
