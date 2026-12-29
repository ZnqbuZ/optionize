use proc_macro2::TokenStream;

use crate::optionize::common::{pqs, qs};
use crate::optionize::mapping::{DefaultValue, Mapping, Types, Value};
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
            let (wrapped, Nest) = (field.managed.wrapped, field.managed.nest());
            if (!wrapped || field.default.is_some()) && Nest.is_none() {
                return TokenStream::new();
            }
            span!(field.span);
            let (local, member) = (&field.local, &field.member.object);
            let validate = Nest.map(|Nest| {
                let Type = &field.Type;
                let validate = field.traits.function(
                    self.ownership.apply_to_type(Nest),
                    pq! { #krate::Upgrade<#Type> },
                    "validate",
                );
                // `validate` takes a reference to the object. If the object is borrowed, it is
                // a reference itself, so `validate` takes a reference to a reference.
                let value = self.ownership.apply_to_value(
                    field.span,
                    if wrapped {
                        q! { #local }
                    } else {
                        q! { &self.#member }
                    },
                );
                let report = field.report(q! { error });
                q! {
                    if let ::core::result::Result::Err(error) = #validate(#value) {
                        failed = true;
                        #report
                    }
                }
            });
            if !wrapped {
                return q! { #validate };
            }
            let missing = field.default.is_none().then(|| {
                let error = field.error(q! { Missing });
                q! {
                    else {
                        failed = true;
                        errors.push(#error);
                    }
                }
            });
            q! {
                if let Option::Some(#local) = &self.#member {
                    #validate
                }
                #missing
            }
        });
        // The code of `upgrade` for the option `default` of the struct. If a field is missing
        // that has no default of its own, it calls the function once, and takes the values of
        // all such fields from the subject that the function returns.
        let _Subject = &self.hidden._Subject;
        let fallback = self.default.as_ref().map(|default| {
            let (span, function) = (default.span(), &default.code);
            span!(span);
            let Signature = {
                let Types {
                    Subject, Object, ..
                } = &self.types;
                q! { fn(&#Object) -> #Subject }
            };
            let fields = self
                .fields
                .iter()
                .filter(|field| matches!(field.default, Some(DefaultValue::Struct)))
                .collect::<Vec<_>>();
            if fields.is_empty() {
                // No field needs the function. Mention it anyway, so that the compiler reports
                // errors in it.
                return q! { let _: #Signature = #function; };
            }
            let skipped = fields
                .iter()
                .filter(|field| field.managed.is_none())
                .map(|field| &field.local)
                .collect::<Vec<_>>();
            let missing = if skipped.is_empty() {
                let members = fields.iter().map(|field| &field.member.object);
                q! { #(self.#members.is_none())||* }
            } else {
                // A skipped field is always missing.
                q! { true }
            };
            let value = call(
                span,
                &[],
                function,
                Signature,
                self.ownership.self_ref(span),
            );
            let members = fields.iter().map(|field| &field.member.subject);
            let locals = fields.iter().map(|field| &field.local).collect::<Vec<_>>();
            let nones = fields.iter().map(|_| q! { Option::None });
            q! {
                let (#(#locals,)*) = if #missing {
                    let #_Subject::Type { #(#members: #locals,)* .. } = #value;
                    (#(Option::Some(#locals),)*)
                } else {
                    (#(#nones,)*)
                };
                #(let #skipped = #skipped.expect("missing field default was prepared");)*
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
            let value = match field.managed {
                Some(_) => {
                    let member = &field.member.object;
                    q! { self.#member.is_none().then(|| #value) }
                }
                // A skipped field is always missing.
                None => value,
            };
            let local = &field.local;
            Some(q! { let #local = #value; })
        });
        // The code of `upgrade` that computes the value of each field in the subject.
        let upgrade = self.collect_errors(self.managed().map(|field| {
            span!(field.span);
            let local = &field.local;
            let value = field.map(
                |value| {
                    field.upgrade(value, |Nest, value| {
                        let Type = &field.Type;
                        let upgrade =
                            field
                                .traits
                                .function(Nest, pq! { #krate::Upgrade<#Type> }, "upgrade");
                        q! { #upgrade(#value) }
                    })
                },
                match field.default {
                    Some(_) => {
                        // The code above has already computed the default, and stored it in a
                        // variable with the same name.
                        let default = q! { #local.expect("missing field default was prepared") };
                        // If the field can fail, `collect_errors` expects an `Option`.
                        if field.managed.is_fallible() {
                            q! { Option::Some(#default) }
                        } else {
                            default
                        }
                    }
                    None => q! { unreachable!("validated field is missing") },
                },
            );
            q! { let #local = #value; }
        }));

        span!(self.span);
        let Types {
            Subject, Source, ..
        } = &self.types;
        self.implement(
            &self.params.source,
            q! { #krate::Upgrade<#Subject> for #Source },
            self.fallible_bounds("Upgrade", "UpgradeErrors")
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
                        #upgrade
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
            let member = &field.member.object;
            if field.managed.wrapped {
                q! { #member: Option::Some(#value), }
            } else {
                q! { #member: #value, }
            }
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
