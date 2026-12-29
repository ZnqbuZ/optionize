use proc_macro2::TokenStream;
use std::ops::Deref;

use crate::optionize::common::ToStringExt;
use crate::optionize::mapping::{FieldIr, Managed, Mapping, Ownership, Types, Value};
use crate::optionize::utils::span;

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
    /// `ErrorKind`, such as `Missing`.
    pub fn error(&self, kind: TokenStream) -> TokenStream {
        span!(self.span);
        let krate = &self.mapping.krate;
        let Types {
            Subject, Object, ..
        } = &self.mapping.types;
        let (subject, object) = (
            self.member.subject.to_string(),
            self.member.object.to_string(),
        );
        q! {
            #krate::Error {
                ty: #krate::TypeInfo::of::<#Subject, #Object>(),
                field: #krate::FieldInfo { subject: #subject, object: #object },
                kind: #krate::ErrorKind::#kind,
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
            let error = self.error(q! { Nested(#into(source)) });
            q! {
                errors.extend(::core::iter::IntoIterator::into_iter(#source).map(|source| #error));
            }
        } else {
            let error = self.error(q! { Convert(#into(#source)) });
            q! { errors.push(#error); }
        }
    }

    /// Generates code that turns the `Result` of `call` into an `Option`. If it is an error,
    /// the code adds that to the variable `errors`, sets `failed`, and the result is `None`.
    fn attempt(&self, call: TokenStream) -> TokenStream {
        span!(self.span);
        let report = self.report(q! { error });
        q! {
            match #call {
                ::core::result::Result::Ok(value) => Option::Some(value),
                ::core::result::Result::Err(error) => {
                    failed = true;
                    #report
                    Option::None
                }
            }
        }
    }

    /// Generates the value that `object` has for the field, as an `Option`: `None` means that
    /// there is no update. `borrow` is `&`, `&mut`, or nothing. This is the only place that
    /// reads a field of the object, so nothing else depends on how the object stores it.
    ///
    /// Usually, the field is such an `Option` itself. If it is flattened, there is always a
    /// value.
    pub fn get(&self, borrow: TokenStream, object: TokenStream) -> TokenStream {
        span!(self.span);
        let member = &self.member.object;
        let place = q! { #borrow #object.#member };
        if self.managed.wrapped {
            place
        } else {
            q! { Option::Some(#place) }
        }
    }

    /// The opposite of [`get`](Self::get): generates what the object stores for `value`.
    pub fn wrap(&self, value: TokenStream) -> TokenStream {
        span!(self.span);
        if self.managed.wrapped {
            q! { Option::Some(#value) }
        } else {
            value
        }
    }

    /// Generates code that turns the value in the object into the value for the subject. The
    /// result is an `Option`. If the object has no value, it is `absent`. After an error, it is
    /// `None`; see [`attempt`](Self::attempt).
    ///
    /// For a nested object, `nested` returns the code for this, which is a call of `stage` or
    /// `upgrade`. Its arguments are the type of the nested object and the value.
    pub fn upgrade(
        &self,
        nested: impl FnOnce(TokenStream, TokenStream) -> TokenStream,
        absent: TokenStream,
    ) -> TokenStream {
        span!(self.span);
        let ownership = &self.mapping.ownership;
        let value = q! { value };
        let upgraded = match &self.managed.value {
            Value::Plain => {
                let value = match ownership {
                    Ownership::Owned => value,
                    Ownership::Borrowed { .. } => {
                        let clone =
                            self.traits
                                .function(&self.Type, pq! { ::core::clone::Clone }, "clone");
                        q! { #clone(#value) }
                    }
                };
                q! { Option::Some(#value) }
            }
            // `upgrade` has already validated the nested object, but it can still fail here.
            // The default function of another field may have changed it in the meantime, if it
            // contains a `Cell` or the like.
            Value::Nested(Nest) => self.attempt(nested(ownership.apply_to_type(Nest), value)),
            Value::Converted(conversion) => {
                let converted = self.call(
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
                    q! { Option::Some(#converted) }
                }
            }
        };
        let source = self.get(ownership.borrow(self.span), q! { self });
        q! {
            match #source {
                Option::Some(value) => #upgraded,
                Option::None => #absent,
            }
        }
    }
}
