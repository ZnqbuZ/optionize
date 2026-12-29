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

use super::mapping::{Mapping, Ownership, Sides, Types, Value};
use super::utils::span;
use field::FieldView;

/// Returns the where clause of `generics` with the additional `bounds`. No bound is repeated.
fn where_clause(
    generics: &Generics,
    bounds: impl IntoIterator<Item = WherePredicate>,
) -> WhereClause {
    let mut where_clause = generics.where_clause.clone().unwrap_or(WhereClause {
        where_token: Default::default(),
        predicates: Punctuated::new(),
    });
    let predicates = &mut where_clause.predicates;
    for bound in bounds {
        if !predicates.iter().any(|known| *known == bound) {
            predicates.push(bound);
        }
    }
    where_clause
}

impl Mapping {
    /// Generates the declarations of the structs, and all implementations. The latter are in a
    /// `const _: () = { .. };`, so that the hidden struct for `TryPatch` is not visible in the
    /// user's module.
    pub fn emit(&self) -> TokenStream {
        span!(self.span);
        let impls = [
            // `Mapped`, which tells the parent of a nested struct what is on the other side of
            // its mapping.
            {
                let krate = &self.krate;
                let Types {
                    Subject, Object, ..
                } = &self.types;
                let (Own, Other) = Sides {
                    subject: Subject,
                    object: Object,
                }
                .relative(self.side);
                self.implement(
                    &self.params.base,
                    q! { #krate::__private::Mapped for #Own },
                    [],
                    q! { type Other = #Other; },
                )
            },
            self.merge(),
            self.try_patch(),
            self.patch(),
            self.try_load(),
            self.retain(),
            self.baseline(),
            self.upgrade(),
            self.downgrade(),
        ];
        let (declarations, lints) = (&self.declarations, &self.lints);
        let allow = self.allow_deprecated.then(|| q! { #[allow(deprecated)] });
        q! {
            #declarations
            #(#lints)*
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
        let where_clause = where_clause(generics, bounds);
        q! {
            #[automatically_derived]
            impl #impl_generics #header #where_clause { #body }
        }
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
                    let Clone = field.traits.disambiguate(pq! { ::core::clone::Clone });
                    vec![pq! { #Type: #Clone }]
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
                    field.traits.disambiguate(pq! { #krate::#Trait<#Type> })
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

    /// Returns the bounds of the implementation of `TryPatch`.
    fn stage_bounds(&self) -> impl Iterator<Item = WherePredicate> {
        // Every nested object has to implement `TryPatch`, even if patching with it never
        // fails, since the macro cannot see whether that is the case. The implementation of
        // `Patch` adds its own bounds.
        self.fallible_bounds("TryPatch", "PatchErrors")
            .chain(self.upgrade_bounds())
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
