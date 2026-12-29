use proc_macro2::TokenStream;

use crate::optionize::common::{pqs, qs};
use crate::optionize::mapping::{DefaultValue, FieldIr, Mapping, Types, Value};
use crate::optionize::utils::{call, span};

impl Mapping {
    pub fn upgrade(&self) -> TokenStream {
        if !self.upgradable {
            return TokenStream::new();
        }
        let krate = &self.krate;
        // The code of `validate` for each field. It adds an error if the field is missing and
        // has no default, and it validates a nested object.
        let validate = self.managed().map(|field| {
            span!(field.span);
            let present = field.managed.nest().map(|Nest| {
                let Type = &field.Type;
                let validate = field.traits.function(
                    self.ownership.apply_to_type(Nest),
                    pq! { #krate::Upgrade<#Type> },
                    "validate",
                );
                // `validate` takes a reference to the object. If the object is borrowed, it is
                // a reference itself, so `validate` takes a reference to a reference.
                let borrow = self.ownership.borrow(field.span);
                let report = field.report(q! { error });
                q! {
                    if let ::core::result::Result::Err(error) = #validate(#borrow value) {
                        failed = true;
                        #report
                    }
                }
            });
            let absent = field.default.is_none().then(|| {
                let error = field.error(q! { Missing });
                q! {
                    failed = true;
                    errors.push(#error);
                }
            });
            let value = field.get(q! { & }, q! { self });
            q! {
                match #value {
                    Option::Some(value) => { #present }
                    Option::None => { #absent }
                }
            }
        });
        // An expression that is true if the object has no value for the field. It never has one
        // for a skipped field.
        let missing = |field: &FieldIr| {
            let value = self.view(field).map(|field| {
                span!(field.span);
                field.get(q! { & }, q! { self })
            });
            span!(field.span);
            match value {
                Some(value) => q! { ::core::matches!(#value, Option::None) },
                None => q! { true },
            }
        };
        // The code of `upgrade` for the option `default` of the struct. If a field is missing
        // that has no default of its own, it calls the function once, and takes the values of
        // all such fields from the subject that the function returns.
        let _Subject = &self.hidden._Subject;
        let fallback = self.default.as_ref().map(|default| {
            let (span, function) = (default.span(), &default.code);
            span!(span);
            let value = {
                let Types {
                    Subject, Object, ..
                } = &self.types;
                call(
                    span,
                    &[],
                    function,
                    q! { fn(&#Object) -> #Subject },
                    self.ownership.self_ref(span),
                )
            };
            let fields = self
                .fields
                .iter()
                .filter(|field| matches!(field.default, Some(DefaultValue::Struct)))
                .collect::<Vec<_>>();
            let missing = fields.iter().map(|field| missing(field));
            let members = fields.iter().map(|field| &field.member.subject);
            let locals = fields.iter().map(|field| &field.local).collect::<Vec<_>>();
            let nones = fields.iter().map(|_| q! { Option::None });
            q! {
                let (#(#locals,)*) = match (false #(|| #missing)*).then(|| #value) {
                    Option::Some(#_Subject::Type { #(#members: #locals,)* .. }) => (#(Option::Some(#locals),)*),
                    Option::None => (#(#nones,)*),
                };
            }
        });
        // The code of `upgrade` for the fields with a default of their own. It runs before any
        // field is moved out of the object, because the functions take a reference to the whole
        // object.
        let defaults = self.fields.iter().filter_map(|field| {
            let Some(DefaultValue::Field(default)) = &field.default else {
                return None;
            };
            span!(field.span);
            let (Type, Object) = (&field.Type, &self.types.Object);
            let value = field.call(
                &default.code,
                q! { fn(&#Object) -> #Type },
                self.ownership.self_ref(field.span),
            );
            let (local, missing) = (&field.local, missing(field));
            Some(q! { let #local = (#missing).then(|| #value); })
        });
        // The code of `upgrade` that computes the value of each field in the subject. If the
        // object has no value, it is the default, which the code above has already stored in a
        // variable with the same name.
        let upgrade = self.managed().map(|field| {
            span!(field.span);
            let local = &field.local;
            let value = field.upgrade(
                |Nest, value| {
                    let Type = &field.Type;
                    let upgrade =
                        field
                            .traits
                            .function(Nest, pq! { #krate::Upgrade<#Type> }, "upgrade");
                    q! { #upgrade(#value) }
                },
                match field.default {
                    Some(_) => q! { #local },
                    None => q! { Option::None },
                },
            );
            q! { let #local = #value; }
        });

        span!(self.span);
        let Types {
            Subject, Source, ..
        } = &self.types;
        self.implement(
            &self.params.source,
            q! { #krate::Upgrade<#Subject> for #Source },
            self.nested_bounds("Upgrade")
                .chain(self.upgrade_bounds())
                .chain(self.fields.iter().flat_map(|field| match &field.default {
                    Some(DefaultValue::Field(default)) => default.bounds.clone(),
                    Some(DefaultValue::Struct) | None => Vec::new(),
                }))
                .chain(
                    self.default
                        .iter()
                        .flat_map(|default| default.bounds.clone()),
                ),
            {
                let fields = self.fields.iter().map(|field| {
                    let (member, local) = (&field.member.subject, &field.local);
                    qs! { field.span => #member: #local, }
                });
                let locals = self
                    .fields
                    .iter()
                    .map(|field| &field.local)
                    .collect::<Vec<_>>();
                q! {
                    type UpgradeErrors = #krate::ErrorCollection;
                    #[inline]
                    fn validate<#_Subject: #krate::Same<#Subject>>(&self) -> ::core::result::Result<(), Self::UpgradeErrors> {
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
                    fn upgrade<#_Subject: #krate::Same<#Subject>>(self) -> ::core::result::Result<#Subject, Self::UpgradeErrors> {
                        <Self as #krate::Upgrade<#Subject>>::validate(&self)?;
                        #fallback
                        #(#defaults)*
                        let mut failed = false;
                        let mut errors = #krate::ErrorCollection::default();
                        #(#upgrade)*
                        let (#(Option::Some(#locals),)*) = (#(#locals,)*) else {
                            return ::core::result::Result::Err(errors);
                        };
                        ::core::result::Result::Ok(#_Subject::Type { #(#fields)* })
                    }
                }
            },
        )
    }

    pub fn downgrade(&self) -> TokenStream {
        let krate = &self.krate;
        let fields = self.managed().map(|field| {
            span!(field.span);
            let value = {
                let Type = &field.Type;
                let value = {
                    let member = &field.member.subject;
                    q! { self.#member }
                };
                match &field.managed.value {
                    Value::Plain => value,
                    Value::Nested(Nest) => {
                        let downgrade = field.traits.function(
                            Type,
                            pq! { #krate::Downgrade<#Nest> },
                            "downgrade",
                        );
                        q! { #downgrade(#value) }
                    }
                    Value::Converted(conversion) => {
                        let Object = &conversion.Object;
                        field.call(
                            &conversion.downgrade.code,
                            q! { fn(#Type) -> #Object },
                            value,
                        )
                    }
                }
            };
            let (member, value) = (&field.member.object, field.wrap(value));
            q! { #member: #value, }
        });

        span!(self.span);
        let Types {
            Subject, Object, ..
        } = &self.types;
        self.implement(
            &self.params.base,
            q! { #krate::Downgrade<#Object> for #Subject },
            // The bounds have a `for<'v>`, so that it is no error if a nested struct does not
            // implement `Downgrade`, or if a field can only be converted into the subject. The
            // struct then just does not implement `Downgrade` either. See `Hidden::binder`.
            self.managed().flat_map(|field| {
                let (Type, span, lifetime) = (&field.Type, field.span, &self.hidden.binder);
                match &field.managed.value {
                    Value::Nested(Nest) => {
                        let Downgrade = field
                            .traits
                            .disambiguate(pqs! { span => #krate::Downgrade<#Nest> });
                        vec![pqs! { span => for<#lifetime> #Type: #Downgrade }]
                    }
                    Value::Converted(conversion) => conversion.downgrade.bounds.clone(),
                    Value::Plain => Vec::new(),
                }
            }),
            {
                let _Object = &self.hidden._Object;
                let marker = &self.marker;
                q! {
                    #[inline]
                    fn downgrade<#_Object: #krate::Same<#Object>>(self) -> #Object {
                        #_Object::Type { #(#fields)* #marker }
                    }
                }
            },
        )
    }
}
