use proc_macro2::TokenStream;

use super::super::field::{Conversion, FieldIr, Managed, Value};
use super::super::mapping::{Receiver, Types};
use super::super::utils::{pqs, span};
use super::{Load, Patch, TryPatch};

impl Load<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject,
            object,
            target,
            ..
        } = &self.types;
        let common = &self.bounds.common;
        let owned = self.implement(
            &self.params.base,
            q! { #krate::Load<#object> for #subject },
            common,
            TokenStream::new(),
        );
        let borrowed = match self.receiver {
            Receiver::Owned => TokenStream::new(),
            Receiver::Borrowed { .. } => self.implement(
                &self.params.target,
                q! { #krate::Load<#target> for #subject },
                common,
                TokenStream::new(),
            ),
        };
        q! { #owned #borrowed }
    }
}

impl TryPatch<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, target, ..
        } = &self.types;
        let header = q! { #krate::TryPatch<#subject> for #target };
        // Every nested object stages through `TryPatch`, since this macro cannot see
        // whether a child can fail; the trait system decides that for `Patch`.
        let where_clause = self.bounds.with(
            self.propagate("TryPatch", "PatchErrors")
                .chain(self.bounds.fallible.iter().cloned())
                .chain(self.bounds.cloned.iter().cloned()),
        );

        if !self.fields.iter().any(FieldIr::fallible) {
            // Nothing can fail, so staging is the object itself.
            return self.implement(
                &self.params.target,
                header,
                &where_clause,
                q! {
                    type Staged = Self;
                    type PatchErrors = #krate::ErrorCollection;
                    #[inline]
                    fn stage(self) -> ::core::result::Result<Self, #krate::ErrorCollection> {
                        ::core::result::Result::Ok(self)
                    }
                    #[inline]
                    fn apply(staged: Self, subject: &mut #subject) {
                        <Self as #krate::Patch<#subject>>::patch(staged, subject)
                    }
                },
            );
        }

        // `stage` runs everything that can fail and keeps the results, then
        // `apply` only writes them, so a failure anywhere in the tree leaves the
        // subject untouched.
        let staged = &self.hidden.staged;
        let (impl_generics, type_generics, _) = self.params.target.split_for_impl();
        let fields = self
            .managed()
            .map(|(field, managed)| self.staged(field, managed));
        let stage = self.collect(
            self.managed()
                .map(|(field, managed)| self.stage(field, managed)),
        );
        let locals = self
            .managed()
            .map(|(field, _)| &field.local)
            .collect::<Vec<_>>();
        let apply = self
            .managed()
            .map(|(field, managed)| self.apply(field, managed));
        let implementation = self.implement(
            &self.params.target,
            header,
            &where_clause,
            q! {
                type Staged = #staged #type_generics;
                type PatchErrors = #krate::ErrorCollection;
                #[inline]
                fn stage(self) -> ::core::result::Result<Self::Staged, Self::PatchErrors> {
                    #stage
                    ::core::result::Result::Ok(#staged {
                        #(#locals: #locals,)*
                        __marker: ::core::marker::PhantomData,
                    })
                }
                #[inline]
                fn apply(staged: Self::Staged, subject: &mut #subject) {
                    let #staged { #(#locals,)* .. } = staged;
                    #(#apply)*
                }
            },
        );
        q! {
            // A nominal type keeps private field types out of the public `Staged`.
            #[doc(hidden)]
            #[allow(private_bounds)]
            pub struct #staged #impl_generics #where_clause {
                #(#fields)*
                #[allow(clippy::type_complexity)]
                __marker: ::core::marker::PhantomData<fn() -> (#subject, #target)>,
            }
            #implementation
        }
    }

    /// The field of the struct behind `TryPatch::Staged`.
    fn staged(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        span!(field.span);
        let staged = match &managed.value {
            Value::Nested(nest) => {
                let nest = self.receiver.through(nest);
                q! { <#nest as #krate::TryPatch<#ty>>::Staged }
            }
            // A conversion happens while staging.
            _ => q! { #ty },
        };
        if managed.wrapped {
            q! { #local: Option<#staged>, }
        } else {
            q! { #local: #staged, }
        }
    }

    /// Stages the field, recording its failures like upgrading does.
    fn stage(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        let fallible = field.fallible();
        span!(field.span);
        // A failed field is `None`, and so is an absent one when it is wrapped,
        // hence the extra layer for it, which `collect` removes.
        let absent = if fallible {
            q! { Option::Some(Option::None) }
        } else {
            q! { Option::None }
        };
        let value = self.present(
            field,
            managed.wrapped,
            |value| {
                let staged = self.lift(field, managed, value, |nest, value| {
                    q! { <#nest as #krate::TryPatch<#ty>>::stage(#value) }
                });
                match (managed.wrapped, fallible) {
                    (true, true) => q! { Option::map(#staged, Option::Some) },
                    (true, false) => q! { Option::Some(#staged) },
                    (false, _) => staged,
                }
            },
            absent,
        );
        q! { let #local = #value; }
    }

    /// Writes the staged field into the subject; nothing here can fail.
    fn apply(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        span!(field.span);
        let value = if managed.wrapped {
            q! { value }
        } else {
            q! { #local }
        };
        let apply = self.assign(field, value, |nest| {
            q! { <#nest as #krate::TryPatch<#ty>>::apply }
        });
        if managed.wrapped {
            q! {
                if let Option::Some(value) = #local {
                    #apply
                }
            }
        } else {
            apply
        }
    }
}

impl Patch<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        // A fallible conversion of its own rules `Patch` out. Otherwise, the object
        // patches infallibly exactly when every nested object does; the unused binder
        // defers those bounds until `Patch` is used, so a fallible child disables this
        // implementation instead of failing to compile.
        if self
            .fields
            .iter()
            .any(|field| field.conversion().and_then(Conversion::fallible).is_some())
        {
            return TokenStream::new();
        }
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, target, ..
        } = &self.types;
        let lifetime = &self.hidden.lifetimes.view;
        let nested = self.nested(|field, nest| {
            let (ty, nest) = (&field.ty, self.receiver.through(nest));
            [pqs! { field.span => for<#lifetime> #nest: #krate::Patch<#ty> }]
        });
        let where_clause = self
            .bounds
            .with(nested.chain(self.bounds.cloned.iter().cloned()));
        let fields = self
            .managed()
            .map(|(field, managed)| self.field(field, managed));
        self.implement(
            &self.params.target,
            q! { #krate::Patch<#subject> for #target },
            &where_clause,
            q! {
                #[inline]
                fn patch(self, subject: &mut #subject) { #(#fields)* }
            },
        )
    }

    fn field(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty) = (&self.krate, &field.ty);
        span!(field.span);
        self.present(
            field,
            managed.wrapped,
            |value| {
                let value = match &managed.value {
                    Value::Plain => self.receiver.take(field.span, value),
                    Value::Nested(_) => value,
                    Value::Converted(conversion) => {
                        // `Patch` is not emitted for a fallible conversion, which would
                        // record its failure into an `errors` that does not exist here.
                        assert!(
                            conversion.fallible().is_none(),
                            "a fallible conversion makes the object fallible to patch"
                        );
                        self.convert(field, conversion, value)
                    }
                };
                let patch = self.assign(field, value, |nest| {
                    q! { <#nest as #krate::Patch<#ty>>::patch }
                });
                q! { { #patch } }
            },
            q! { {} },
        )
    }
}
