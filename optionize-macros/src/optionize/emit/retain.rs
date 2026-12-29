use proc_macro2::TokenStream;
use syn::WherePredicate;

use super::where_clause;
use crate::optionize::common::pqs;
use crate::optionize::mapping::{Managed, Mapping, Side, Types, Value};
use crate::optionize::utils::span;

impl Mapping {
    pub fn retain(&self) -> TokenStream {
        let krate = &self.krate;
        // For each field, code that removes the update if the baseline already has the value,
        // and sets `remains` to true if the update is still there after that.
        let fields = self.managed().map(|field| {
            span!(field.span);
            // An expression that is true if `value`, the update in the patch, equals `baseline`,
            // the value in the view of the baseline. `None` if the two cannot be compared.
            let same = {
                let (Type, index) = (&field.Type, field.traits.index);
                match &field.managed.value {
                    // Always call the copy of `PartialEq` here. If the field is a function
                    // pointer, a direct call of `PartialEq::eq` triggers the lint
                    // `unpredictable_function_pointer_comparisons` in the user's crate.
                    Value::Plain => Some(q! { #krate::__private::field::PartialEq::<#index>::__optionize_eq(&*value, baseline) }),
                    Value::Nested(Nest) => Some(
                        q! { !<#Nest as #krate::Retain<#Type>>::retain_view(value, baseline) },
                    ),
                    // The two values have different types, so they cannot be compared.
                    Value::Converted(_) => None,
                }
            };
            let (local, member) = (&field.local, &field.member.object);
            match (field.managed.wrapped, same) {
                (true, Some(same)) => q! {
                    if let (Option::Some(value), Option::Some(baseline)) =
                        (self.#member.as_mut(), baseline.#local)
                        && #same
                    {
                        self.#member = Option::None;
                    }
                    remains |= self.#member.is_some();
                },
                (true, None) => q! { remains |= self.#member.is_some(); },
                // A flattened field cannot be set to `None`, so the update stays in the patch
                // even if the baseline already has the value.
                (false, Some(same)) => q! {
                    let value = &mut self.#member;
                    remains |= baseline.#local.is_none_or(|baseline| !#same);
                },
                (false, None) => q! { remains = true; },
            }
        });

        span!(self.span);
        let Types {
            Subject, Object, ..
        } = &self.types;
        let (View, binder) = (&self.hidden.View, &self.hidden.binder);
        let (_, type_generics, _) = self.params.view.split_for_impl();
        self.implement(
            &self.params.base,
            q! { #krate::Retain<#Subject, #Object> for #Object },
            // The bounds that are necessary to compare the fields. They have a `for<'v>`, so
            // that it is no error if a type cannot be compared. The object then just does not
            // implement `Retain`. See `Hidden::binder`.
            self.schema_bounds().chain(self.managed().filter_map(|field| {
                let (Type, index, span) = (&field.Type, field.traits.index, field.span);
                match &field.managed.value {
                    Value::Plain => Some(pqs! { span => for<#binder> #Type: #krate::__private::field::PartialEq<#index> }),
                    Value::Nested(Nest) => {
                        Some(pqs! { span => for<#binder> #Nest: #krate::Retain<#Type> })
                    }
                    Value::Converted(_) => None,
                }
            })),
            q! {
                #[inline]
                fn retain_view<#binder>(&mut self, baseline: #View #type_generics) -> bool
                where #Subject: #binder, #Object: #binder {
                    let mut remains = false;
                    #(#fields)*
                    remains
                }
            },
        )
    }

    /// Generates the hidden struct [`View`](crate::optionize::mapping::Hidden::View), and two
    /// implementations of `Schema` that create it: one for the subject, and one for the object.
    pub fn schema(&self) -> TokenStream {
        let krate = &self.krate;
        let (View, binder, this) = (&self.hidden.View, &self.hidden.binder, &self.hidden.this);
        let fields = self.fields.iter().map(|field| {
            span!(field.span);
            let (Type, visibility, local) = (&field.Type, &field.visibility, &field.local);
            let Type = match field.managed.as_ref().and_then(Managed::nest) {
                Some(Nest) => q! { <#Nest as #krate::Schema<#Type>>::View<#binder> },
                None => q! { &#binder #Type },
            };
            q! { #visibility #local: Option<#Type>, }
        });
        let views = [Side::Subject, Side::Object].map(|side| {
            self.fields
                .iter()
                .map(|field| {
                    span!(field.span);
                    let (Type, local) = (&field.Type, &field.local);
                    let nest = field.managed.as_ref().and_then(Managed::nest);
                    let view = match (side, &field.managed) {
                        // The subject has a value for every field.
                        (Side::Subject, _) => {
                            let member = &field.member.subject;
                            let value = match nest {
                                Some(Nest) => {
                                    q! { <#Type as #krate::Schema<#Type, #Nest>>::view(&self.#member) }
                                }
                                None => q! { &self.#member },
                            };
                            q! { Option::Some(#value) }
                        }
                        // The object does not have a skipped field. The value of a converted
                        // field has a different type than in the subject, so the view, which is
                        // the same for both, cannot contain it.
                        (Side::Object, None)
                        | (
                            Side::Object,
                            Some(Managed {
                                value: Value::Converted(_),
                                ..
                            }),
                        ) => q! { Option::None },
                        (Side::Object, Some(managed)) => {
                            let member = &field.member.object;
                            let value = if managed.wrapped {
                                q! { self.#member.as_ref() }
                            } else {
                                q! { Option::Some(&self.#member) }
                            };
                            match nest {
                                Some(Nest) => {
                                    q! { #value.map(<#Nest as #krate::Schema<#Type>>::view) }
                                }
                                None => value,
                            }
                        }
                    };
                    q! { #local: #view, }
                })
                .collect::<TokenStream>()
        });

        span!(self.span);
        let Types {
            Subject, Object, ..
        } = &self.types;
        let (impl_generics, type_generics, _) = self.params.view.split_for_impl();
        let declaration = {
            let where_clause = where_clause(&self.params.view, self.schema_bounds());
            let locals = self.fields.iter().map(|field| &field.local);
            q! {
                // `View` is a public type, and the compiler does not allow private types in it,
                // but the type of a field may be private. A struct can have private fields of
                // such types.
                #[doc(hidden)]
                #[allow(private_bounds)]
                pub struct #View #impl_generics #where_clause {
                    #(#fields)*
                    #[allow(clippy::type_complexity)]
                    __marker: ::core::marker::PhantomData<fn() -> &#binder (#Subject, #Object)>,
                }
                impl #impl_generics ::core::default::Default for #View #type_generics #where_clause {
                    fn default() -> Self {
                        Self { #(#locals: Option::None,)* __marker: ::core::marker::PhantomData }
                    }
                }
            }
        };
        let [subject, object] = views;
        let implementations = [
            (
                Subject,
                subject,
                // Only the subject needs these bounds, and only if it is used as a baseline.
                // They have a `for<'v>`, so that a nested object also works with a subject
                // that does not implement `Schema`. See `Hidden::binder`.
                self.managed()
                    .filter_map(|field| {
                        let (Type, Nest) = (&field.Type, field.managed.nest()?);
                        Some(pqs! { field.span => for<#binder> #Type: #krate::Schema<#Type, #Nest> })
                    })
                    .collect::<Vec<_>>(),
            ),
            (Object, object, Vec::new()),
        ]
        .map(|(Owner, fields, bounds)| {
            self.implement(
                &self.params.base,
                q! { #krate::Schema<#Subject, #Object> for #Owner },
                self.schema_bounds().chain(bounds),
                q! {
                    type View<#binder> = #View #type_generics
                    where #Subject: #binder, #Object: #binder;
                    #[inline]
                    fn view<#this>(&#this self) -> <#Object as #krate::Schema<#Subject>>::View<#this>
                    where #Subject: #this, #Object: #this {
                        #View { #fields __marker: ::core::marker::PhantomData }
                    }
                },
            )
        });
        q! { #declaration #(#implementations)* }
    }

    /// Returns the bounds of [`View`](crate::optionize::mapping::Hidden::View). It contains the
    /// view of every nested object.
    fn schema_bounds(&self) -> impl Iterator<Item = WherePredicate> {
        self.managed().filter_map(|field| {
            let (krate, Type, Nest) = (&self.krate, &field.Type, field.managed.nest()?);
            Some(pqs! { field.span => #Nest: #krate::Schema<#Type> })
        })
    }
}
