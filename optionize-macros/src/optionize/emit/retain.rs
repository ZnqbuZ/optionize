use proc_macro2::TokenStream;

use super::super::common::{pqs, qs};
use super::super::field::{FieldIr, Managed, Value};
use super::super::mapping::{Lifetimes, Types};
use super::super::utils::span;
use super::{Retain, Schema};

impl Schema<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, object, ..
        } = &self.types;
        let Lifetimes {
            view: lifetime,
            this,
        } = &self.hidden.lifetimes;
        let view = &self.hidden.view;
        // Only the view itself carries its lifetime; the impls name it per item.
        let (impl_generics, type_generics, where_clause) = self.params.view.split_for_impl();

        let fields = self.fields.iter().map(|field| {
            let FieldIr {
                ty,
                visibility,
                local,
                ..
            } = field;
            let ty = match field.nest() {
                Some(nest) => qs! { field.span => <#nest as #krate::Schema<#ty>>::View<#lifetime> },
                None => qs! { field.span => &#lifetime #ty },
            };
            qs! { field.span => #visibility #local: Option<#ty>, }
        });
        let locals = self.fields.iter().map(|field| &field.local);
        let declaration = q! {
            // A nominal view keeps private field types out of public associated types.
            // The anonymous const keeps the helper out of the surrounding namespace.
            #[doc(hidden)]
            #[allow(private_bounds)]
            pub struct #view #impl_generics #where_clause {
                #(#fields)*
                #[allow(clippy::type_complexity)]
                __marker: ::core::marker::PhantomData<fn() -> &#lifetime (#subject, #object)>,
            }
            impl #impl_generics ::core::default::Default for #view #type_generics #where_clause {
                fn default() -> Self {
                    Self { #(#locals: Option::None,)* __marker: ::core::marker::PhantomData }
                }
            }
        };

        let fields = self.fields.iter().map(|field| self.object(field));
        let own = self.implement(
            &self.params.base,
            q! { #krate::Schema<#subject> for #object },
            &self.bounds.common,
            q! {
                type View<#lifetime> = #view #type_generics
                where #subject: #lifetime, Self: #lifetime;
                #[inline]
                fn view<#this>(&#this self) -> <Self as #krate::Schema<#subject>>::View<#this>
                where #subject: #this, Self: #this {
                    #view { #(#fields)* __marker: ::core::marker::PhantomData }
                }
            },
        );

        // Only complete baselines need nested subject views. Defer these bounds so
        // concrete nested objects remain usable without subject implementations.
        let where_clause = self.bounds.with(self.nested(|field, nest| {
            let ty = &field.ty;
            [pqs! { field.span => for<#lifetime> #ty: #krate::Schema<#ty, #nest> }]
        }));
        let fields = self.fields.iter().map(|field| self.subject(field));
        let paired = self.implement(
            &self.params.base,
            q! { #krate::Schema<#subject, #object> for #subject },
            &where_clause,
            q! {
                type View<#lifetime> = #view #type_generics
                where #subject: #lifetime, #object: #lifetime;
                #[inline]
                fn view<#this>(&#this self) -> <#object as #krate::Schema<#subject>>::View<#this>
                where #subject: #this, #object: #this {
                    #view { #(#fields)* __marker: ::core::marker::PhantomData }
                }
            },
        );

        q! { #declaration #own #paired }
    }

    /// The view of the object's field.
    fn object(&self, field: &FieldIr) -> TokenStream {
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        let member = &field.member.object;
        span!(field.span);
        let view = match field.managed() {
            Some(Managed { wrapped, value }) if !matches!(value, Value::Converted(_)) => {
                let view = if *wrapped {
                    q! { self.#member.as_ref() }
                } else {
                    q! { Option::Some(&self.#member) }
                };
                match value {
                    Value::Nested(nest) => q! { #view.map(<#nest as #krate::Schema<#ty>>::view) },
                    _ => view,
                }
            }
            // The object lacks a skipped field. The two sides of a converted one
            // hold different types, so the shared view cannot borrow it. Either
            // way, the object reports an unknown baseline field.
            _ => q! { Option::None },
        };
        q! { #local: #view, }
    }

    /// The view of the subject's field.
    fn subject(&self, field: &FieldIr) -> TokenStream {
        let (krate, ty, local) = (&self.krate, &field.ty, &field.local);
        let member = &field.member.subject;
        span!(field.span);
        let view = match field.nest() {
            Some(nest) => q! { <#ty as #krate::Schema<#ty, #nest>>::view(&self.#member) },
            None => q! { &self.#member },
        };
        q! { #local: Option::Some(#view), }
    }
}

impl Retain<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, object, ..
        } = &self.types;
        let (view, lifetime) = (&self.hidden.view, &self.hidden.lifetimes.view);
        let (_, type_generics, _) = self.params.view.split_for_impl();
        let where_clause = self.bounds.with(self.managed().filter_map(|(field, managed)| {
            let (ty, index) = (&field.ty, field.index);
            match &managed.value {
                Value::Plain => {
                    Some(pqs! { field.span => for<#lifetime> #ty: #krate::__private::field::PartialEq<#index> })
                }
                // The unused binder defers concrete comparison bounds until
                // Retain is used, keeping other operations available without it.
                Value::Nested(nest) => Some(pqs! { field.span => for<#lifetime> #nest: #krate::Retain<#ty> }),
                // Converted fields have no comparable view entry.
                Value::Converted(_) => None,
            }
        }));
        let fields = self
            .managed()
            .map(|(field, managed)| self.field(field, managed));
        self.implement(
            &self.params.base,
            q! { #krate::Retain<#subject, #object> for #object },
            &where_clause,
            q! {
                #[inline]
                fn retain_view<#lifetime>(&mut self, baseline: #view #type_generics) -> bool
                where #subject: #lifetime, #object: #lifetime {
                    let mut remains = false;
                    #(#fields)*
                    remains
                }
            },
        )
    }

    fn field(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let krate = &self.krate;
        let FieldIr {
            ty, index, local, ..
        } = field;
        let member = &field.member.object;
        span!(field.span);
        let nest = match &managed.value {
            Value::Plain => None,
            Value::Nested(nest) => Some(nest),
            // A converted field has no comparable view entry; any stored update is kept.
            Value::Converted(_) if managed.wrapped => {
                return q! { remains |= self.#member.is_some(); };
            }
            Value::Converted(_) => return q! { remains = true; },
        };
        match (managed.wrapped, nest) {
            (true, None) => q! {
                if let (Option::Some(value), Option::Some(baseline)) =
                    (self.#member.as_ref(), baseline.#local)
                    && #krate::__private::field::PartialEq::<#index>::__optionize_eq(value, baseline)
                {
                    self.#member = Option::None;
                }
                remains |= self.#member.is_some();
            },
            (false, None) => q! {
                remains |= baseline.#local.is_none_or(|baseline| {
                    !#krate::__private::field::PartialEq::<#index>::__optionize_eq(&self.#member, baseline)
                });
            },
            (true, Some(nest)) => q! {
                if let (Option::Some(value), Option::Some(baseline)) =
                    (self.#member.as_mut(), baseline.#local)
                    && !<#nest as #krate::Retain<#ty>>::retain_view(value, baseline)
                {
                    self.#member = Option::None;
                }
                remains |= self.#member.is_some();
            },
            (false, Some(nest)) => q! {
                remains |= baseline.#local.is_none_or(|baseline| {
                    <#nest as #krate::Retain<#ty>>::retain_view(&mut self.#member, baseline)
                });
            },
        }
    }
}
