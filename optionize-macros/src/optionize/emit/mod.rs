//! The impls of the mapping. Each trait is a view of the [`Mapping`] whose `emit`
//! writes its impls, and whose other methods write what each field adds to them.
//!
//! The generated code names its locals (`self`, `subject`, `errors`, ...) with
//! the mixed-site spans of `q!`, which keeps them apart from the user's tokens.

mod convert;
mod merge;
mod patch;
mod schema;

use darling::util::Override;
use proc_macro2::{Span, TokenStream};
use quote::ToTokens;
use std::ops::Deref;
use syn::{Generics, Type, WhereClause, WherePredicate};

use super::field::{Conversion, FieldIr, Managed, UpgradeConversion, Value};
use super::mapping::Mapping;
use super::utils::span;

macro_rules! views {
    ($($(#[$attr:meta])* $name:ident,)*) => {$(
        $(#[$attr])*
        struct $name<'m>(&'m Mapping);

        impl Deref for $name<'_> {
            type Target = Mapping;

            fn deref(&self) -> &Mapping {
                self.0
            }
        }
    )*};
}

views! {
    /// `Schema` for the object and for the subject, with the hidden view they share.
    Schema,
    Retain,
    Load,
    Downgrade,
    Optionize,
    Merge,
    /// `TryPatch`, with the hidden type that holds what staging produced.
    TryPatch,
    Patch,
    Upgrade,
}

/// Every impl of the mapping.
pub(super) fn impls(mapping: &Mapping) -> TokenStream {
    [
        Schema(mapping).emit(),
        Retain(mapping).emit(),
        Load(mapping).emit(),
        Downgrade(mapping).emit(),
        Optionize(mapping).emit(),
        Merge(mapping).emit(),
        TryPatch(mapping).emit(),
        Patch(mapping).emit(),
        Upgrade(mapping).emit(),
    ]
    .into_iter()
    .collect()
}

/// What a failure is recorded as.
#[derive(Clone, Copy)]
enum Failure {
    /// The errors of a nested object.
    Nested,
    /// The error of a fallible conversion.
    Convert,
}

impl Mapping {
    /// `impl Trait for Type`, written as `header`, declaring `generics`.
    fn implement(
        &self,
        generics: &Generics,
        header: TokenStream,
        where_clause: &WhereClause,
        body: TokenStream,
    ) -> TokenStream {
        span!(self.span);
        let (impl_generics, _, _) = generics.split_for_impl();
        q! {
            #[automatically_derived]
            impl #impl_generics #header #where_clause { #body }
        }
    }

    /// The fields the object keeps, with how it keeps them.
    fn managed(&self) -> impl Iterator<Item = (&FieldIr, &Managed)> {
        self.fields
            .iter()
            .filter_map(|field| Some((field, field.managed()?)))
    }

    /// The bounds `bound` gives for every nested field and its object.
    fn nested<'m, Bounds: IntoIterator<Item = WherePredicate>>(
        &'m self,
        bound: impl Fn(&FieldIr, &Type) -> Bounds + 'm,
    ) -> impl Iterator<Item = WherePredicate> + 'm {
        self.fields
            .iter()
            .filter_map(move |field| Some(bound(field, field.nest()?)))
            .flatten()
    }

    /// The bounds that carry the fallible trait `name` with its `errors` to every
    /// nested object.
    fn propagate<'m>(
        &'m self,
        name: &'m str,
        errors: &'m str,
    ) -> impl Iterator<Item = WherePredicate> + 'm {
        let krate = &self.krate;
        self.nested(move |field, nest| {
            let (ty, nest) = (&field.ty, self.receiver.through(nest));
            let span = Span::mixed_site().located_at(field.span);
            let (name, errors) = (
                syn::Ident::new(name, span),
                syn::Ident::new(errors, span),
            );
            span!(field.span);
            [
                pq! { #nest: #krate::#name<#ty> },
                // Only the yielded errors are boxed; their collection may borrow.
                pq! { <<#nest as #krate::#name<#ty>>::#errors as ::core::iter::IntoIterator>::Item: 'static },
            ]
        })
    }

    /// Records `error`, a failure of `field`, into `errors`.
    fn record(&self, field: &FieldIr, failure: Failure, error: TokenStream) -> TokenStream {
        let (krate, ty) = (&self.krate, &self.info);
        let info = field.info(krate);
        span!(field.span);
        // `Into` rather than `Box::new` so an error type that is not itself
        // `core::error::Error` still works when it converts into the boxed source,
        // such as `anyhow::Error`.
        let into = q! { ::core::convert::Into::into };
        match failure {
            Failure::Nested => q! {
                errors.extend(::core::iter::IntoIterator::into_iter(#error).map(|error| #krate::Error::Nested {
                    ty: #ty,
                    field: #info,
                    source: #into(error),
                }));
            },
            Failure::Convert => q! {
                errors.push(#krate::Error::Convert {
                    ty: #ty,
                    field: #info,
                    source: #into(#error),
                });
            },
        }
    }

    /// `Some` of what `call` returns, or `None` once its failure is recorded.
    fn attempt(&self, field: &FieldIr, failure: Failure, call: TokenStream) -> TokenStream {
        span!(field.span);
        let record = self.record(field, failure, q! { error });
        q! {
            match #call {
                ::core::result::Result::Ok(value) => Option::Some(value),
                ::core::result::Result::Err(error) => {
                    #record
                    Option::None
                }
            }
        }
    }

    /// `lets`, which record the failures of the fields into `errors`; then the
    /// return of those failures, if any; then the fallible locals unwrapped.
    fn collect(&self, lets: impl Iterator<Item = TokenStream>) -> TokenStream {
        let krate = &self.krate;
        let unwrap = self
            .fields
            .iter()
            .filter(|field| field.fallible())
            .map(|field| {
                let local = &field.local;
                span!(field.span);
                q! {
                    let #local = match #local {
                        Option::Some(value) => value,
                        Option::None => unreachable!("a failed field was reported"),
                    };
                }
            });
        span!(self.span);
        q! {
            // Every field runs before returning, to report all failures.
            #[allow(unused_mut)]
            let mut errors = #krate::ErrorCollection::default();
            #(#lets)*
            if !errors.is_empty() {
                return ::core::result::Result::Err(errors);
            }
            #(#unwrap)*
        }
    }

    /// The field read from the object and given to `present`; when the object
    /// wraps it, only if it is there, with `absent` otherwise.
    fn present(
        &self,
        field: &FieldIr,
        wrapped: bool,
        present: impl FnOnce(TokenStream) -> TokenStream,
        absent: TokenStream,
    ) -> TokenStream {
        let place = self.receiver.read(field.span, &field.member.object);
        if !wrapped {
            return present(place);
        }
        span!(field.span);
        let present = present(q! { value });
        q! {
            match #place {
                Option::Some(value) => #present,
                Option::None => #absent,
            }
        }
    }

    /// The subject's value of a field from the object's `value`: what
    /// `nested(nest, value)` makes of a nested object, its conversion, or itself.
    /// A nested object, and a conversion that can fail, give an `Option` that is
    /// `None` once the failure is recorded.
    fn lift(
        &self,
        field: &FieldIr,
        managed: &Managed,
        value: TokenStream,
        nested: impl FnOnce(TokenStream, TokenStream) -> TokenStream,
    ) -> TokenStream {
        match &managed.value {
            Value::Plain => self.receiver.take(field.span, value),
            // A default callback can change a sibling's shared interior state, so a
            // child can fail here after it validated. Collect its errors and let
            // the other fields report theirs.
            Value::Nested(nest) => {
                let result = nested(self.receiver.through(nest), value);
                self.attempt(field, Failure::Nested, result)
            }
            Value::Converted(conversion) => self.convert(field, conversion, value),
        }
    }

    /// The object's `value` of a converted field as the subject's; an `Option`
    /// when the conversion can fail.
    fn convert(&self, field: &FieldIr, conversion: &Conversion, value: TokenStream) -> TokenStream {
        let (ty, object, span) = (&field.ty, &conversion.object, field.span);
        // A function borrows the value of a borrowed object, so the result may
        // borrow from it, while the traits take it by value.
        let from = self.receiver.through(object);
        span!(span);
        match &conversion.upgrade {
            UpgradeConversion::Infallible(Some(function)) => {
                call(span, function, q! { fn(#from) -> #ty }, value)
            }
            UpgradeConversion::Infallible(None) => {
                let value = self.receiver.take(span, value);
                q! { ::core::convert::Into::into(#value) }
            }
            // The error type is inferred from the function; recording it checks
            // its bounds.
            UpgradeConversion::Fallible(Override::Explicit(function)) => {
                let signature = q! { fn(#from) -> ::core::result::Result<#ty, _> };
                self.attempt(
                    field,
                    Failure::Convert,
                    call(span, function, signature, value),
                )
            }
            UpgradeConversion::Fallible(Override::Inherit) => {
                let value = self.receiver.take(span, value);
                let tried = q! { <#ty as ::core::convert::TryFrom<#object>>::try_from(#value) };
                self.attempt(field, Failure::Convert, tried)
            }
        }
    }

    /// Writes `value` into the field of `subject`, or hands it to the function
    /// `nested(nest)` names for a nested object.
    fn assign(
        &self,
        field: &FieldIr,
        value: TokenStream,
        nested: impl FnOnce(TokenStream) -> TokenStream,
    ) -> TokenStream {
        let member = &field.member.subject;
        span!(field.span);
        match field.nest() {
            Some(nest) => {
                let function = nested(self.receiver.through(nest));
                q! { #function(#value, &mut subject.#member); }
            }
            None => q! { subject.#member = #value; },
        }
    }
}

/// `function` applied to `argument`. Coercing it to a function pointer of
/// `signature` gives an untyped closure parameter its type, and accepts a path.
fn call(
    span: Span,
    function: impl ToTokens,
    signature: TokenStream,
    argument: TokenStream,
) -> TokenStream {
    span!(span);
    q! {
        {
            let function: #signature = #function;
            function(#argument)
        }
    }
}
