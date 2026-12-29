use proc_macro2::TokenStream;

use crate::optionize::common::pqs;
use crate::optionize::mapping::{Mapping, Types};
use crate::optionize::utils::span;

impl Mapping {
    pub fn merge(&self) -> TokenStream {
        let krate = &self.krate;
        // For each field, an expression that is true if the field does not hold an update. For
        // a nested object, this is the result of its own `is_empty`. Any other value is always
        // an update.
        let empty = self.managed().map(|field| {
            span!(field.span);
            let (Type, member) = (&field.Type, &field.member.object);
            let empty = match field.managed.nest() {
                Some(Nest) => field
                    .traits
                    .function(Nest, pq! { #krate::Merge<#Type> }, "is_empty"),
                None => q! { |_| false },
            };
            if field.managed.wrapped {
                q! { self.#member.as_ref().is_none_or(#empty) }
            } else {
                q! { (#empty)(&self.#member) }
            }
        });
        let fields = self.managed().map(|field| {
            span!(field.span);
            let (Type, member) = (&field.Type, &field.member.object);
            let merge = field.managed.nest().map(|Nest| {
                field
                    .traits
                    .function(Nest, pq! { #krate::Merge<#Type> }, "merge")
            });
            match (field.managed.wrapped, merge) {
                (true, Some(merge)) => q! {
                    match (&mut self.#member, other.#member) {
                        (Option::Some(this), Option::Some(other)) => #merge(this, other),
                        (Option::None, Option::Some(other)) => self.#member = Option::Some(other),
                        _ => {}
                    }
                },
                (true, None) => q! {
                    if Option::is_some(&other.#member) {
                        self.#member = other.#member;
                    }
                },
                (false, Some(merge)) => q! {
                    #merge(&mut self.#member, other.#member);
                },
                (false, None) => q! {
                    self.#member = other.#member;
                },
            }
        });

        span!(self.span);
        let Types {
            Subject, Object, ..
        } = &self.types;
        self.implement(
            &self.params.base,
            q! { #krate::Merge<#Subject> for #Object },
            self.managed().filter_map(|field| {
                let Nest = field.managed.nest()?;
                let (Type, span) = (&field.Type, field.span);
                let Merge = field
                    .traits
                    .disambiguate(pqs! { span => #krate::Merge<#Type> });
                Some(pqs! { span => #Nest: #Merge })
            }),
            q! {
                #[inline]
                fn is_empty(&self) -> bool { true #(&& #empty)* }
                #[inline]
                fn merge(&mut self, other: Self) { #(#fields)* }
            },
        )
    }
}
