//! Generates the implementations. [`Mapping`] has one method for each trait.
//!
//! The generated functions have variables such as `subject` and `errors`. They cannot conflict
//! with the code of the user inside of these functions, because `q!` gives them a mixed-site
//! span: the compiler treats such a variable as different from one with the same name in the
//! user's code.

mod field;
mod merge;
mod patch;
mod retain;
mod upgrade;

use proc_macro2::{Ident, Span, TokenStream};
use syn::punctuated::Punctuated;
use syn::{Generics, WhereClause, WherePredicate};

use super::mapping::{Mapping, Ownership, Value};
use super::utils::span;
use field::FieldView;

impl Mapping {
    /// Generates the declarations of the structs, and all implementations. The latter are in a
    /// `const _: () = { .. };`, so that the hidden structs for `TryPatch` and `Schema` are not
    /// visible in the user's module.
    pub fn emit(&self) -> TokenStream {
        span!(self.span);
        let impls = [
            self.merge(),
            self.try_patch(),
            self.patch(),
            self.load(),
            self.retain(),
            self.schema(),
            self.upgrade(),
            self.optionize(),
            self.downgrade(),
        ];
        let declarations = &self.declarations;
        let allow = self.allow_deprecated.then(|| q! { #[allow(deprecated)] });
        q! {
            #declarations
            #allow
            const _: () = { #(#impls)* };
        }
    }

    /// Generates an implementation. `header` is the part `Trait for Type`.
    fn implement(
        &self,
        generics: &Generics,
        header: TokenStream,
        bounds: impl IntoIterator<Item = WherePredicate>,
        body: TokenStream,
    ) -> TokenStream {
        span!(self.span);
        let (impl_generics, _, _) = generics.split_for_impl();
        let where_clause = self.where_clause(generics, bounds);
        q! {
            #[automatically_derived]
            impl #impl_generics #header #where_clause { #body }
        }
    }

    /// Returns the where clause of `generics` with the bounds that all implementations have, and
    /// the additional `bounds`. No bound is repeated.
    fn where_clause(
        &self,
        generics: &Generics,
        bounds: impl IntoIterator<Item = WherePredicate>,
    ) -> WhereClause {
        let common = self.managed().flat_map(|field| {
            span!(field.span);
            let (krate, Type) = (&self.krate, &field.Type);
            match &field.managed.value {
                Value::Nested(Nest) => vec![
                    pq! { #Nest: #krate::Schema<#Type> },
                    pq! { #Nest: #krate::Optionize<#Type> },
                    pq! { #Nest: #krate::Merge<#Type> },
                ],
                Value::Converted(conversion) => {
                    let mut bounds = conversion.downgrade.bounds.clone();
                    // Only patching and upgrading require `TryFrom`, and `Clone` for a borrowed
                    // object, which is the second bound. See `upgrade_bounds`.
                    if !conversion.fallible {
                        bounds.extend(conversion.upgrade.bounds.first().cloned());
                    }
                    bounds
                }
                Value::Plain => Vec::new(),
            }
        });
        let mut where_clause = generics.where_clause.clone().unwrap_or(WhereClause {
            where_token: Default::default(),
            predicates: Punctuated::new(),
        });
        let predicates = &mut where_clause.predicates;
        for bound in common.chain(bounds) {
            if !predicates.iter().any(|known| *known == bound) {
                predicates.push(bound);
            }
        }
        where_clause
    }

    /// Returns all fields that are not skipped.
    fn managed(&self) -> impl Iterator<Item = FieldView<'_>> {
        self.fields.iter().filter_map(|field| {
            Some(FieldView {
                mapping: self,
                field,
                managed: field.managed.as_ref()?,
            })
        })
    }

    /// Returns the bounds that are necessary to turn the values in the object into those of the
    /// subject. For a converted field, these are the bounds of the conversion. For a field that
    /// is neither converted nor nested, this is `Clone` if the object is borrowed, because the
    /// value cannot be moved out of a reference.
    fn upgrade_bounds(&self) -> impl Iterator<Item = WherePredicate> {
        self.managed()
            .flat_map(|field| match (&field.managed.value, &self.ownership) {
                (Value::Converted(conversion), _) => conversion.upgrade.bounds.clone(),
                (Value::Plain, Ownership::Borrowed { .. }) => {
                    span!(field.span);
                    let Type = &field.Type;
                    vec![pq! { #Type: ::core::clone::Clone }]
                }
                _ => Vec::new(),
            })
    }

    /// Returns bounds that require the trait `name` of every nested object, which is `TryPatch`
    /// or `Upgrade`. `errors` is the name of the associated type for the errors of this trait.
    fn fallible_bounds(&self, name: &str, errors: &str) -> impl Iterator<Item = WherePredicate> {
        self.managed()
            .filter_map(move |field| {
                let Nest = self.ownership.apply_to_type(field.managed.nest()?);
                span!(field.span);
                let [Trait, Errors] = [name, errors]
                    .map(|name| Ident::new(name, Span::mixed_site().located_at(field.span)));
                let Trait = {
                    let (krate, Type) = (&self.krate, &field.Type);
                    q! { #krate::#Trait<#Type> }
                };
                Some([
                    pq! { #Nest: #Trait },
                    // The object stores each error of the nested object in a box, which
                    // requires `'static`. The collection of the errors is not stored, so it may
                    // borrow.
                    pq! { <<#Nest as #Trait>::#Errors as ::core::iter::IntoIterator>::Item: 'static },
                ])
            })
            .flatten()
    }

    /// Generates code that computes the values of all fields, and returns the errors of all of
    /// them.
    ///
    /// `lets` contains one `let` statement for each field. If the field can fail, its variable
    /// is an `Option`. After an error, it is `None`, and the error has been added to the
    /// variable `errors`. The code after these statements returns `errors` if any of the
    /// variables is `None`. Otherwise, it takes the values out of the `Option`s.
    fn collect_errors(&self, lets: impl Iterator<Item = TokenStream>) -> TokenStream {
        span!(self.span);
        let fallible = self
            .managed()
            .filter(|field| field.managed.is_fallible())
            .map(|FieldView { field, .. }| &field.local)
            .collect::<Vec<_>>();
        if fallible.is_empty() {
            return q! { #(#lets)* };
        }
        let krate = &self.krate;
        q! {
            // Return the errors only after all fields have been computed, to report all of
            // them.
            let mut errors = #krate::ErrorCollection::default();
            #(#lets)*
            let (#(Option::Some(#fallible),)*) = (#(#fallible,)*) else {
                return ::core::result::Result::Err(errors);
            };
        }
    }
}
