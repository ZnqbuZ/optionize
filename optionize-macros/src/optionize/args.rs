mod attrs;
mod values;

use darling::util::{Flag, Override};
use darling::{FromAttributes, FromMeta};
use proc_macro2::Ident;
use syn::spanned::Spanned;
use syn::{Expr, LitStr, Type, TypePath};

use super::common::{Bounded, Crate};

pub use attrs::{AttributeArgs, inherit};
pub use values::{DefaultArg, KeyedValue, TypeArg};

#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub struct OptionizedArgs {
    #[darling(rename = "crate")]
    pub krate: Option<Crate>,
}

/// The options that both a struct and a field can have.
#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub struct GeneralArgs {
    pub name: Option<LitStr>,
    #[darling(flatten)]
    pub attrs: AttributeArgs,
}

#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub struct MarkedArgs {
    pub name: Option<Ident>,
    #[darling(flatten)]
    pub attrs: AttributeArgs,
}

/// The options in `wrapped(...)`. They apply to every field that the object wraps in `Option`.
#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub struct WrappedArgs {
    #[darling(flatten)]
    pub attrs: AttributeArgs,
}

#[derive(Debug, Default, FromAttributes)]
#[darling(default, attributes(optionize), and_then = Self::check)]
pub struct StructArgs {
    #[darling(flatten)]
    pub general: GeneralArgs,
    pub partial: Flag,
    pub marked: Option<KeyedValue<Override<MarkedArgs>>>,
    pub wrapped: Option<KeyedValue<WrappedArgs>>,
    /// The type of the object. If it is a reference, such as `&Object` or `&'a Object`, the macro
    /// implements `TryPatch`, `Patch`, and `Upgrade` for this reference instead of `Object`. The
    /// same applies to `name`.
    pub object: Option<TypeArg<Type>>,
    pub subject: Option<TypeArg<TypePath>>,
    pub default: Option<KeyedValue<Override<DefaultArg>>>,
}

impl StructArgs {
    fn check(self) -> darling::Result<Self> {
        let mut errors = darling::Error::accumulator();

        if let (Some(Subject), Some(Object)) = (&self.subject, &self.object) {
            errors.push(
                darling::Error::custom("`subject` and `object` cannot be combined")
                    .with_span(&Subject.span().join(Object.span()).unwrap_or(Subject.span())),
            );
        }

        if self.object.is_some() || self.subject.is_some() {
            if let Some(name) = &self.general.name {
                errors.push(
                    darling::Error::custom(
                        "`name` cannot be used when `object` or `subject` is specified",
                    )
                    .with_span(name),
                );
            }

            if let Some(span) = self.general.attrs.span() {
                errors.push(
                    darling::Error::custom(
                        "`attrs` cannot be used when `object` or `subject` is specified",
                    )
                    .with_span(&span),
                );
            }
        }

        if self.object.is_some() {
            // Both options change the declaration of the object, but with `object = ...`, the
            // user has already declared it.
            for (name, span) in [
                ("marked", self.marked.as_ref().map(KeyedValue::span)),
                ("wrapped", self.wrapped.as_ref().map(KeyedValue::span)),
            ] {
                if let Some(span) = span {
                    errors.push(
                        darling::Error::custom(format!(
                            "`{name}` cannot be used when `object` is specified"
                        ))
                        .with_span(&span),
                    );
                }
            }
        }

        if self.partial.is_present()
            && let Some(default) = &self.default
        {
            errors.push(
                darling::Error::custom("`default` cannot be used with `partial`")
                    .with_span(&default.span()),
            );
        }

        errors.finish_with(self)
    }
}

/// The functions in `with(...)`, for a field with `as`.
///
/// `from` converts the `as` type into the type of the annotated field, and `into` converts the
/// type of the field into the `as` type. `try_from` and `try_into` do the same, but return a
/// `Result`; if no function is given for them, the conversion uses `TryFrom`. `eq` compares a
/// value of the field's type, its first argument, with a value of the `as` type.
#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub struct WithArgs {
    pub from: Option<Bounded<Expr>>,
    pub into: Option<Bounded<Expr>>,
    pub try_from: Option<KeyedValue<Override<Bounded<Expr>>>>,
    pub try_into: Option<KeyedValue<Override<Bounded<Expr>>>>,
    pub eq: Option<Bounded<Expr>>,
}

#[derive(Debug, Default, FromAttributes)]
#[darling(default, attributes(optionize), and_then = Self::check)]
pub struct FieldArgs {
    #[darling(flatten)]
    pub general: GeneralArgs,
    pub flatten: Flag,
    pub nest: Option<KeyedValue<Override<TypeArg<TypePath>>>>,
    #[darling(rename = "as")]
    pub r#as: Option<TypeArg<Type>>,
    pub with: Option<KeyedValue<WithArgs>>,
    pub skip: Flag,
    pub default: Option<KeyedValue<Override<DefaultArg>>>,
}

impl FieldArgs {
    fn check(self) -> darling::Result<Self> {
        if self.skip.is_present()
            && (self.general.name.is_some()
                || self.general.attrs.span().is_some()
                || self.flatten.is_present()
                || self.nest.is_some()
                || self.r#as.is_some()
                || self.with.is_some())
        {
            // `skip` rules out all of these options, so errors about how they are combined with
            // each other would be pointless.
            return Err(
                darling::Error::custom("`skip` can only be combined with `default`")
                    .with_span(&self.skip.span()),
            );
        }

        let mut errors = darling::Error::accumulator();

        if self.flatten.is_present()
            && let Some(default) = &self.default
        {
            errors.push(
                darling::Error::custom("`default` cannot be used with `flatten`")
                    .with_span(&default.span()),
            );
        }

        if let Some(Type) = &self.r#as
            && self.nest.is_some()
        {
            errors.push(
                darling::Error::custom("`as` cannot be used with `nest`").with_span(&Type.span()),
            );
        }

        if let Some(with) = &self.with {
            if self.r#as.is_none() {
                errors.push(darling::Error::custom("`with` requires `as`").with_span(&with.span()));
            }
            if with.from.is_none()
                && with.into.is_none()
                && with.try_from.is_none()
                && with.try_into.is_none()
                && with.eq.is_none()
            {
                errors.push(
                    darling::Error::custom(
                        "`with` requires `from`, `into`, `try_from`, `try_into`, or `eq`",
                    )
                    .with_span(&with.span()),
                );
            }
            for (fallible, plain, option, conflicts) in [
                ("try_from", "from", &with.try_from, with.from.is_some()),
                ("try_into", "into", &with.try_into, with.into.is_some()),
            ] {
                if let (Some(option), true) = (option, conflicts) {
                    errors.push(
                        darling::Error::custom(format!(
                            "`{fallible}` cannot be combined with `{plain}`"
                        ))
                        .with_span(&option.span()),
                    );
                }
            }
        }

        errors.finish_with(self)
    }
}
