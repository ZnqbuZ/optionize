use proc_macro2::TokenStream;

use super::{FieldView, where_clause};
use crate::optionize::common::pqs;
use crate::optionize::mapping::{Mapping, Types, Value};
use crate::optionize::utils::span;

impl Mapping {
    /// Generates the implementation of `TryPatch`, and the hidden struct that is its type
    /// `Staged`.
    pub fn try_patch(&self) -> TokenStream {
        let krate = &self.krate;
        let Types {
            Subject, Source, ..
        } = &self.types;
        let header = {
            span!(self.span);
            q! { #krate::TryPatch<#Subject> for #Source }
        };
        // Every nested object has to implement `TryPatch`, even if patching with it never
        // fails, since the macro cannot see whether that is the case. The implementation of
        // `Patch` adds its own bounds.
        let bounds = self
            .fallible_bounds("TryPatch", "PatchErrors")
            .chain(self.upgrade_bounds())
            .collect::<Vec<_>>();
        if !self.managed().any(|field| field.managed.is_fallible()) {
            // Nothing can fail, so `stage` returns the object itself.
            span!(self.span);
            return self.implement(
                &self.params.source,
                header,
                bounds,
                q! {
                    type Staged = Self;
                    type PatchErrors = #krate::ErrorCollection;
                    #[inline]
                    fn stage(self) -> ::core::result::Result<Self, #krate::ErrorCollection> {
                        ::core::result::Result::Ok(self)
                    }
                    #[inline]
                    fn apply(staged: Self, subject: &mut #Subject) {
                        <Self as #krate::Patch<#Subject>>::patch(staged, subject)
                    }
                },
            );
        }

        // The fields of this struct. For a nested object, this is what its own `stage` returns.
        // For any other field, it is the new value for the subject.
        let fields = self.managed().map(|field| {
            span!(field.span);
            let Staged = {
                let Type = &field.Type;
                match &field.managed.value {
                    Value::Nested(Nest) => {
                        let Nest = self.ownership.apply_to_type(Nest);
                        q! { <#Nest as #krate::TryPatch<#Type>>::Staged }
                    }
                    // `stage` has already converted the value, so this is the type in the
                    // subject.
                    _ => q! { #Type },
                }
            };
            let local = &field.local;
            if field.managed.wrapped {
                q! { #local: Option<#Staged>, }
            } else {
                q! { #local: #Staged, }
            }
        });
        // The code of `stage`. It does everything that can fail, and `apply` only writes the
        // results. So if anything fails, here or in a nested object, the subject is still
        // unchanged.
        let stage = self.collect_errors(self.managed().map(|field| {
            span!(field.span);
            let value = {
                let fallible = field.managed.is_fallible();
                field.map(
                    |value| {
                        let staged = field.upgrade(value, |Nest, value| {
                            let Type = &field.Type;
                            let stage = field.traits.function(
                                Nest,
                                pq! { #krate::TryPatch<#Type> },
                                "stage",
                            );
                            q! { #stage(#value) }
                        });
                        match (field.managed.wrapped, fallible) {
                            (true, true) => q! { Option::map(#staged, Option::Some) },
                            (true, false) => q! { Option::Some(#staged) },
                            (false, _) => staged,
                        }
                    },
                    // The value if the object has no update for the field. If the field can
                    // fail, `None` would mean that it has failed. It is `Some(None)` then, and
                    // `collect_errors` removes the outer `Some`.
                    if fallible {
                        q! { Option::Some(Option::None) }
                    } else {
                        q! { Option::None }
                    },
                )
            };
            let local = &field.local;
            q! { let #local = #value; }
        }));
        let apply = self.managed().map(|field| {
            span!(field.span);
            let local = &field.local;
            let apply = {
                let value = if field.managed.wrapped {
                    q! { value }
                } else {
                    q! { #local }
                };
                let (Type, member) = (&field.Type, &field.member.subject);
                match field.managed.nest() {
                    Some(Nest) => {
                        let apply = field.traits.function(
                            self.ownership.apply_to_type(Nest),
                            pq! { #krate::TryPatch<#Type> },
                            "apply",
                        );
                        q! { #apply(#value, &mut subject.#member); }
                    }
                    None => q! { subject.#member = #value; },
                }
            };
            if field.managed.wrapped {
                q! {
                    if let Option::Some(value) = #local {
                        #apply
                    }
                }
            } else {
                apply
            }
        });

        span!(self.span);
        let Staged = &self.hidden.Staged;
        let (impl_generics, type_generics, _) = self.params.source.split_for_impl();

        let declaration = {
            let where_clause = where_clause(&self.params.source, bounds.clone());
            q! {
                // A tuple would not work here. `Staged` is a public type, and the compiler does
                // not allow private types in it, but the type of a field may be private. A
                // struct can have private fields of such types.
                #[doc(hidden)]
                #[allow(private_bounds)]
                pub struct #Staged #impl_generics #where_clause {
                    #(#fields)*
                    #[allow(clippy::type_complexity)]
                    __marker: ::core::marker::PhantomData<fn() -> (#Subject, #Source)>,
                }
            }
        };

        let implementation = self.implement(&self.params.source, header, bounds, {
            let locals = self
                .managed()
                .map(|FieldView { field, .. }| &field.local)
                .collect::<Vec<_>>();
            q! {
                type Staged = #Staged #type_generics;
                type PatchErrors = #krate::ErrorCollection;
                #[inline]
                fn stage(self) -> ::core::result::Result<Self::Staged, Self::PatchErrors> {
                    #stage
                    ::core::result::Result::Ok(#Staged {
                        #(#locals: #locals,)*
                        __marker: ::core::marker::PhantomData,
                    })
                }
                #[inline]
                fn apply(staged: Self::Staged, subject: &mut #Subject) {
                    let #Staged { #(#locals,)* .. } = staged;
                    #(#apply)*
                }
            }
        });

        q! {
            #declaration
            #implementation
        }
    }

    pub fn patch(&self) -> TokenStream {
        // If one of the conversions can fail, the object does not implement `Patch`.
        if self
            .managed()
            .any(|field| field.managed.conversion().is_some_and(|it| it.fallible))
        {
            return TokenStream::new();
        }
        let krate = &self.krate;
        let fields = self.managed().map(|field| {
            span!(field.span);
            let (Type, member) = (&field.Type, &field.member.subject);
            field.map(
                |value| match field.managed.nest() {
                    Some(Nest) => {
                        let patch = field.traits.function(
                            self.ownership.apply_to_type(Nest),
                            pq! { #krate::Patch<#Type> },
                            "patch",
                        );
                        q! { { #patch(#value, &mut subject.#member); } }
                    }
                    // The conversion cannot fail, so this code does not use the variable
                    // `errors`, which does not exist here.
                    None => {
                        let value = field.upgrade(value, |_, value| value);
                        q! { { subject.#member = #value; } }
                    }
                },
                q! { {} },
            )
        });

        span!(self.span);
        let Types {
            Subject, Source, ..
        } = &self.types;
        self.implement(
            &self.params.source,
            q! { #krate::Patch<#Subject> for #Source },
            // Every nested object has to implement `Patch` as well. The bound has a `for<'v>`,
            // so that it is no error if one does not. The parent then just does not implement
            // `Patch` either. See `Hidden::binder`.
            self.managed()
                .filter_map(|field| {
                    let Nest = self.ownership.apply_to_type(field.managed.nest()?);
                    let (Type, span, lifetime) = (&field.Type, field.span, &self.hidden.binder);
                    Some(pqs! { span => for<#lifetime> #Nest: #krate::Patch<#Type> })
                })
                .chain(self.upgrade_bounds()),
            q! {
                #[inline]
                fn patch(self, subject: &mut #Subject) { #(#fields)* }
            },
        )
    }

    pub fn load(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            Subject, Source, ..
        } = &self.types;
        self.implement(
            &self.params.source,
            q! { #krate::Load<#Source> for #Subject },
            [],
            TokenStream::new(),
        )
    }
}
