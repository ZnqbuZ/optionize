use darling::util::Override;
use proc_macro2::TokenStream;

use super::super::args::{FunctionArg, Keyed};
use super::super::common::{pqs, qs};
use super::super::field::{DefaultRule, FieldIr, Managed, Value};
use super::super::mapping::Types;
use super::super::utils::span;
use super::{Downgrade, Failure, Optionize, Upgrade, call};

impl Optionize<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, object, ..
        } = &self.types;
        let marker = &self.marker;
        let fields = self
            .managed()
            .map(|(field, managed)| self.field(field, managed));
        self.implement(
            &self.params.base,
            q! { #krate::Optionize<#subject> for #object },
            &self.bounds.common,
            q! {
                #[inline]
                fn optionize(subject: #subject) -> Self {
                    #[allow(clippy::init_numbered_fields)]
                    Self { #(#fields)* #marker }
                }
            },
        )
    }

    fn field(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty) = (&self.krate, &field.ty);
        let member = &field.member;
        let subject = &member.subject;
        span!(field.span);
        let value = q! { subject.#subject };
        let value = match &managed.value {
            Value::Plain => value,
            Value::Nested(nest) => q! { <#nest as #krate::Optionize<#ty>>::optionize(#value) },
            Value::Converted(conversion) => {
                let object = &conversion.object;
                match &conversion.downgrade {
                    Some(function) => call(field.span, function, q! { fn(#ty) -> #object }, value),
                    None => q! { ::core::convert::Into::into(#value) },
                }
            }
        };
        let object = &member.object;
        if managed.wrapped {
            q! { #object: Option::Some(#value), }
        } else {
            q! { #object: #value, }
        }
    }
}

impl Downgrade<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, object, ..
        } = &self.types;
        self.implement(
            &self.params.base,
            q! { #krate::Downgrade<#object> for #subject },
            &self.bounds.common,
            TokenStream::new(),
        )
    }
}

impl Upgrade<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        let Some(span) = self.upgradable else {
            return TokenStream::new();
        };
        span!(span);
        let krate = &self.krate;
        let Types {
            subject,
            constructor,
            target,
            ..
        } = &self.types;

        let where_clause = {
            let defaults = self.fields.iter().filter_map(|field| {
                let ty = &field.ty;
                matches!(field.default, Some(DefaultRule::Field(Override::Inherit)))
                    .then(|| pqs! { field.span => #ty: ::core::default::Default })
            });
            let default = self
                .default
                .as_ref()
                .filter(|default| matches!(***default, Override::Inherit))
                .map(|default| pqs! { default.span() => #subject: ::core::default::Default });
            self.bounds.with(
                self.propagate("Upgrade", "UpgradeErrors")
                    .chain(self.bounds.fallible.iter().cloned())
                    .chain(self.bounds.cloned.iter().cloned())
                    .chain(defaults)
                    .chain(default),
            )
        };

        let validate = self
            .managed()
            .map(|(field, managed)| self.validate(field, managed));
        let default = self.default.as_ref().map(|default| self.fallback(default));
        let defaults = self.fields.iter().map(|field| self.default(field));
        let upgrade = self.collect(
            self.managed()
                .map(|(field, managed)| self.upgrade(field, managed)),
        );
        let fields = self.fields.iter().map(|field| {
            let (member, local) = (&field.member.subject, &field.local);
            qs! { field.span => #member: #local, }
        });
        self.implement(
            &self.params.target,
            q! { #krate::Upgrade<#subject> for #target },
            &where_clause,
            q! {
                type UpgradeErrors = #krate::ErrorCollection;
                #[inline]
                fn validate(&self) -> ::core::result::Result<(), Self::UpgradeErrors> {
                    let mut failed = false;
                    let mut errors = #krate::ErrorCollection::default();
                    #(#validate)*
                    if !failed {
                        ::core::result::Result::Ok(())
                    } else {
                        ::core::result::Result::Err(errors)
                    }
                }
                #[inline]
                fn upgrade(self) -> ::core::result::Result<#subject, Self::UpgradeErrors> {
                    <Self as #krate::Upgrade<#subject>>::validate(&self)?;
                    #default
                    #(#defaults)*
                    #upgrade
                    #[allow(clippy::init_numbered_fields)]
                    ::core::result::Result::Ok(#constructor { #(#fields)* })
                }
            },
        )
    }

    /// Reports the field when it is missing without a default, and validates a
    /// nested object.
    fn validate(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let Managed { wrapped, value } = managed;
        let nest = match value {
            Value::Nested(nest) => Some(nest),
            _ => None,
        };
        if (!wrapped || field.default.is_some()) && nest.is_none() {
            return TokenStream::new();
        }
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        let member = &field.member.object;
        span!(field.span);

        let validate = nest.map(|nest| {
            let nest = self.receiver.through(nest);
            let value = if *wrapped {
                q! { #local }
            } else {
                q! { &self.#member }
            };
            // `validate` takes `&self`, which is a reference to the reference of
            // a borrowed child.
            let value = self.receiver.borrow(field.span, value);
            let record = self.record(field, Failure::Nested, q! { error });
            q! {
                if let ::core::result::Result::Err(error) = <#nest as #krate::Upgrade<#ty>>::validate(#value) {
                    failed = true;
                    #record
                }
            }
        });
        if !wrapped {
            return q! { #validate };
        }

        let missing = field.default.is_none().then(|| {
            let (ty, info) = (&self.info, field.info(krate));
            q! {
                else {
                    failed = true;
                    errors.push(#krate::Error::Missing { ty: #ty, field: #info });
                }
            }
        });
        q! {
            if let Option::Some(#local) = &self.#member {
                #validate
            }
            #missing
        }
    }

    /// The field's value in the subject, or `None` when it fails.
    fn upgrade(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        span!(field.span);
        let missing = match field.default {
            Some(_) => {
                // Defaults were prepared before moving any field from self.
                let default = q! { #local.expect("missing field default was prepared") };
                // A fallible field is an `Option` here, so its default is wrapped to match.
                if field.fallible() {
                    q! { Option::Some(#default) }
                } else {
                    default
                }
            }
            None => q! { unreachable!("validated field is missing") },
        };
        let value = self.present(
            field,
            managed.wrapped,
            |value| {
                self.lift(field, managed, value, |nest, value| {
                    q! { <#nest as #krate::Upgrade<#ty>>::upgrade(#value) }
                })
            },
            missing,
        );
        q! { let #local = #value; }
    }

    /// The value the field's own `default` gives, prepared before moving any field.
    fn default(&self, field: &FieldIr) -> TokenStream {
        let Some(DefaultRule::Field(default)) = &field.default else {
            return TokenStream::new();
        };
        let (ty, local, object) = (&field.ty, &field.local, &self.types.object);
        span!(field.span);
        let function = match default {
            Override::Explicit(function) => q! { #function },
            Override::Inherit => q! { |_| <#ty as ::core::default::Default>::default() },
        };
        let argument = self.receiver.object(field.span);
        let value = call(field.span, function, q! { fn(&#object) -> #ty }, argument);
        // A skipped field is always missing.
        let value = match field.managed() {
            Some(_) => {
                let member = &field.member.object;
                q! { self.#member.is_none().then(|| #value) }
            }
            None => value,
        };
        q! { let #local = #value; }
    }

    /// The struct's `default`: the subject it returns is built at most once, when
    /// a field relying on it is missing, and split into the values of those fields.
    fn fallback(&self, default: &Keyed<Override<FunctionArg>>) -> TokenStream {
        let span = default.span();
        let Types {
            subject,
            constructor,
            object,
            ..
        } = &self.types;
        span!(span);
        let function = match &**default {
            Override::Explicit(function) => q! { #function },
            Override::Inherit => q! { |_| <#subject as ::core::default::Default>::default() },
        };
        let signature = q! { fn(&#object) -> #subject };
        let fields = self
            .fields
            .iter()
            .filter(|field| matches!(field.default, Some(DefaultRule::Struct)))
            .collect::<Vec<_>>();
        if fields.is_empty() {
            // Nothing relies on the function, but it is still checked.
            return q! { let _: #signature = #function; };
        }

        let skipped = fields
            .iter()
            .filter(|field| field.managed().is_none())
            .map(|field| &field.local)
            .collect::<Vec<_>>();
        let missing = if skipped.is_empty() {
            let members = fields.iter().map(|field| &field.member.object);
            q! { #(self.#members.is_none())||* }
        } else {
            // A skipped field is always missing.
            q! { true }
        };
        let members = fields.iter().map(|field| &field.member.subject);
        let locals = fields.iter().map(|field| &field.local).collect::<Vec<_>>();
        let nones = fields.iter().map(|_| q! { Option::None });
        let value = call(span, function, signature, self.receiver.object(span));
        q! {
            let (#(#locals,)*) = if #missing {
                let #constructor { #(#members: #locals,)* .. } = #value;
                (#(Option::Some(#locals),)*)
            } else {
                (#(#nones,)*)
            };
            #(let #skipped = #skipped.expect("missing field default was prepared");)*
        }
    }
}
