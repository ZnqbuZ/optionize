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
            let empty = match field.managed.nest() {
                Some(Nest) => {
                    let Type = &field.Type;
                    let is_empty =
                        field
                            .traits
                            .function(Nest, pq! { #krate::Merge<#Type> }, "is_empty");
                    q! { #is_empty(value) }
                }
                None => q! { false },
            };
            let value = field.get(q! { & }, q! { self });
            q! {
                match #value {
                    Option::Some(value) => #empty,
                    Option::None => true,
                }
            }
        });
        let fields = self.managed().map(|field| {
            span!(field.span);
            let member = &field.member.object;
            let replace = {
                let value = field.wrap(q! { value });
                q! { self.#member = #value }
            };
            // If both have an update for a nested object, merge them. Otherwise, the one from
            // `other` replaces the one here.
            let merge = match field.managed.nest() {
                Some(Nest) => {
                    let Type = &field.Type;
                    let merge = field
                        .traits
                        .function(Nest, pq! { #krate::Merge<#Type> }, "merge");
                    let this = field.get(q! { &mut }, q! { self });
                    q! {
                        match #this {
                            Option::Some(this) => #merge(this, value),
                            Option::None => #replace,
                        }
                    }
                }
                None => replace,
            };
            let other = field.get(TokenStream::new(), q! { other });
            q! {
                if let Option::Some(value) = #other {
                    #merge;
                }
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
