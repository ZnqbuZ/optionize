use proc_macro2::TokenStream;
use std::ops::Deref;

use crate::optionize::common::ToStringExt;
use crate::optionize::mapping::{FieldIr, Managed, Mapping, Ownership, Types, Value};
use crate::optionize::utils::{call, span};

/// A field that is not skipped, together with the mapping it belongs to.
#[derive(Clone, Copy)]
pub struct FieldView<'m> {
    pub mapping: &'m Mapping,
    pub field: &'m FieldIr,
    pub managed: &'m Managed,
}

impl Deref for FieldView<'_> {
    type Target = FieldIr;

    fn deref(&self) -> &FieldIr {
        self.field
    }
}

impl FieldView<'_> {
    /// Generates an expression that creates an error of this field. `kind` is the variant of
    /// `Error`, such as `Missing`. All variants but this one have a `source`.
    pub fn error(&self, kind: TokenStream, source: Option<TokenStream>) -> TokenStream {
        span!(self.span);
        let krate = &self.mapping.krate;
        let Types {
            Subject, Object, ..
        } = &self.mapping.types;
        let ty = {
            let (subject, object) = (Subject.to_string(), Object.to_string());
            q! { #krate::TypeInfo { subject: #subject, object: #object } }
        };
        let (subject, object) = (
            self.member.subject.to_string(),
            self.member.object.to_string(),
        );
        let field = if subject == object {
            q! { #krate::FieldInfo::Identical(#subject) }
        } else {
            q! { #krate::FieldInfo::Renamed { original: #subject, optionized: #object } }
        };
        let source = source.map(|source| q! { source: #source, });
        q! {
            #krate::Error::#kind {
                ty: #ty,
                field: #field,
                #source
            }
        }
    }

    /// Generates code that adds `source` to the variable `errors`, as the source of an error of
    /// this field. If the field is a nested object, `source` is a collection of errors, and all
    /// of them are added.
    pub fn report(&self, source: TokenStream) -> TokenStream {
        span!(self.span);
        // Use `Into` and not `Box::new`, because some error types convert into a
        // `Box<dyn Error>` but do not implement `Error` themselves, such as `anyhow::Error`.
        let into = q! { ::core::convert::Into::into };
        if self.managed.nest().is_some() {
            let error = self.error(q! { Nested }, Some(q! { #into(source) }));
            q! {
                errors.extend(::core::iter::IntoIterator::into_iter(#source).map(|source| #error));
            }
        } else {
            let error = self.error(q! { Convert }, Some(q! { #into(#source) }));
            q! { errors.push(#error); }
        }
    }

    /// Generates code that turns the `Result` of `call` into an `Option`. If it is an error,
    /// the code adds that to the variable `errors`, and the result is `None`.
    pub fn attempt(&self, call: TokenStream) -> TokenStream {
        span!(self.span);
        let report = self.report(q! { error });
        q! {
            match #call {
                ::core::result::Result::Ok(value) => Option::Some(value),
                ::core::result::Result::Err(error) => {
                    #report
                    Option::None
                }
            }
        }
    }

    /// Generates code that reads the field from the object, which is `self`, and does something
    /// with the value.
    ///
    /// `map` gets the expression for the value, and returns the code that uses it. If the field
    /// is an `Option` in the object, this code only runs if there is a value. If there is none,
    /// the result is `absent`.
    pub fn map(
        &self,
        map: impl FnOnce(TokenStream) -> TokenStream,
        absent: TokenStream,
    ) -> TokenStream {
        span!(self.span);
        // The expression moves the value out of the object, or borrows it if the object is
        // borrowed.
        let place = {
            let member = &self.member.object;
            self.mapping
                .ownership
                .apply_to_value(self.span, q! { self.#member })
        };
        if !self.managed.wrapped {
            return map(place);
        }
        let mapped = map(q! { value });
        q! {
            match #place {
                Option::Some(value) => #mapped,
                Option::None => #absent,
            }
        }
    }

    /// Generates code that turns `value`, the value of the field in the object, into the value
    /// for the subject.
    ///
    /// For a nested object, `nested` returns the code for this, which is a call of `stage` or
    /// `upgrade`. Its arguments are the type of the nested object and the value. If the field
    /// can fail, the result of the generated code is an `Option`; see
    /// [`attempt`](Self::attempt).
    pub fn upgrade(
        &self,
        value: TokenStream,
        nested: impl FnOnce(TokenStream, TokenStream) -> TokenStream,
    ) -> TokenStream {
        span!(self.span);
        let ownership = &self.mapping.ownership;
        match &self.managed.value {
            Value::Plain => match ownership {
                Ownership::Owned => value,
                Ownership::Borrowed { .. } => {
                    let clone =
                        self.traits
                            .function(&self.Type, pq! { ::core::clone::Clone }, "clone");
                    q! { #clone(#value) }
                }
            },
            // `upgrade` has already validated the nested object, but it can still fail here.
            // The default function of another field may have changed it in the meantime, if it
            // contains a `Cell` or the like.
            Value::Nested(Nest) => self.attempt(nested(ownership.apply_to_type(Nest), value)),
            Value::Converted(conversion) => {
                let converted = call(
                    self.span,
                    &conversion.upgrade.code,
                    {
                        let (Type, Source) =
                            (&self.Type, ownership.apply_to_type(&conversion.Object));
                        if conversion.fallible {
                            // The compiler infers the type of the error. The code from
                            // `attempt` requires that it converts into a box.
                            q! { fn(#Source) -> ::core::result::Result<#Type, _> }
                        } else {
                            q! { fn(#Source) -> #Type }
                        }
                    },
                    value,
                );
                if conversion.fallible {
                    self.attempt(converted)
                } else {
                    converted
                }
            }
        }
    }
}
