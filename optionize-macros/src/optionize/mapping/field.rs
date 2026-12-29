use darling::FromAttributes;
use darling::util::Override;
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident};
use syn::spanned::Spanned;
use syn::{Error, Expr, Field, Index, Lifetime, Member, Result, Type};

use super::{Ownership, Side, Sides, Traits};
use crate::optionize::args::{AttributeArgs, FieldArgs, KeyedValue, inherit};
use crate::optionize::common::{Bounded, Crate, ToStringExt, is_own, lints, pqs};
use crate::optionize::utils::{call, contains, format, is_lifetime, located_at, span};

/// A field of the subject, with everything that is necessary to generate code for it.
pub struct FieldIr {
    /// The type of the field in the subject. The type in the object is in `managed`.
    pub Type: Type,
    /// Writes the paths of the traits that the two types of the field have to implement.
    pub traits: Traits,
    /// The name of the field in both structs, or its index in a tuple struct.
    pub member: Sides<Member>,
    /// What the object stores for the field. `None` if the field is skipped, since the object
    /// does not have it then.
    pub managed: Option<Managed>,
    /// How to fill the field if the object has no value for it. `None` if this is an error, or
    /// cannot happen.
    pub default: Option<DefaultValue>,
    /// The attributes on the field that set lint levels. They also apply to the functions that
    /// the user has written in the options of the field.
    lints: Vec<TokenStream>,
    /// The location for errors about the field: its attributes `#[optionize(...)]`, or its name
    /// and type if it has none.
    pub span: Span,
    /// The name of the variable that contains the value of this field in a generated function.
    pub local: Ident,
}

/// What the object stores for a field that is not skipped.
pub struct Managed {
    /// Whether the type in the object is wrapped in an `Option`. `flatten` prevents this.
    pub wrapped: bool,
    pub value: Value,
}

impl Managed {
    /// Returns the type of the nested object, if the field has `nest`.
    pub fn nest(&self) -> Option<&Type> {
        match &self.value {
            Value::Nested(Nest) => Some(Nest.as_ref()),
            _ => None,
        }
    }

    /// Returns the conversions of the field, if it has `as`.
    pub fn conversion(&self) -> Option<&Conversion> {
        match &self.value {
            Value::Converted(conversion) => Some(conversion.as_ref()),
            _ => None,
        }
    }

    /// Returns the conversions of the field and its function in `with(eq = ...)`, if it has
    /// one.
    pub fn comparison(&self) -> Option<(&Conversion, &Bounded<Expr>)> {
        let conversion = self.conversion()?;
        Some((conversion, conversion.eq.as_ref()?))
    }

    /// Returns whether the field can cause an error when an object is staged or upgraded. If
    /// so, the generated code stores its value as an `Option` at first; see
    /// `Mapping::collect_errors`.
    ///
    /// This is the case for a conversion that returns a `Result`. It is also assumed for every
    /// nested object, since the macro cannot see whether the nested struct contains such a
    /// conversion.
    pub fn is_fallible(&self) -> bool {
        self.nest().is_some() || self.conversion().is_some_and(|it| it.fallible)
    }
}

/// The kind of value that the object stores, inside of the `Option` if it is wrapped in one.
pub enum Value {
    /// A value of the same type as in the subject.
    Plain,
    /// A nested object of this type, because of `nest`.
    Nested(Box<Type>),
    /// A value of another type, because of `as`.
    Converted(Box<Conversion>),
}

/// The type of a field in the object, and the conversions between it and the type in the
/// subject.
pub struct Conversion {
    /// The type of the field in the object.
    pub Object: Type,
    /// The function that converts the value of the subject into that of the object.
    pub downgrade: Bounded<Expr>,
    /// The function that converts the value of the object into that of the subject.
    pub upgrade: Bounded<Expr>,
    /// Whether `upgrade` returns a `Result`.
    pub fallible: bool,
    /// The function in `with(eq = ...)`. It returns whether a value of the annotated field and
    /// a value of the `as` type are equal.
    eq: Option<Bounded<Expr>>,
}

/// How upgrading fills a field for which the object has no value.
pub enum DefaultValue {
    /// With the result of this function, which is the `default` of the field.
    Field(Bounded<Expr>),
    /// With the value of the same field in the subject that the `default` of the struct
    /// returns.
    Struct,
}

/// What [`FieldIr::new`] has to know about the struct in order to read a field.
pub struct Context<'c> {
    pub krate: &'c Crate,
    /// The name of the annotated struct, which replaces `{}` in types.
    pub ident: &'c Ident,
    pub ownership: &'c Ownership,
    /// See [`Hidden::binder`](super::Hidden::binder).
    pub binder: &'c Lifetime,
    /// The type of the annotated struct, which replaces `Self`.
    pub SelfType: TokenStream,
    /// Whether the object implements `Upgrade`, which it does unless there is `partial`.
    pub upgradable: bool,
    /// Whether the struct has the option `object`.
    pub has_object: bool,
    /// Whether the struct has the option `default`.
    pub has_default: bool,
    /// Whether the annotated struct is the subject or the object.
    pub side: Side,
    /// The lists in `wrapped(attrs(...))`.
    pub attrs: AttributeArgs,
}

impl FieldIr {
    /// Generates a call of `function`, which the user has written in an option of this field.
    /// See [`call`].
    pub fn call(
        &self,
        function: impl ToTokens,
        Signature: TokenStream,
        argument: TokenStream,
    ) -> TokenStream {
        call(self.span, &self.lints, function, Signature, argument)
    }

    /// Reads the options of `field`, and returns the result together with the declaration of
    /// the field in the object.
    ///
    /// `index` is the position of the field in the subject. `position` is its position in the
    /// object, which is different if there are skipped fields in front of it. If the field
    /// itself is skipped, `position` and the returned declaration have no meaning.
    pub fn new(
        mut field: Field,
        index: usize,
        position: usize,
        context: &Context<'_>,
    ) -> Result<(Self, Field)> {
        let args = FieldArgs::from_attributes(&field.attrs)?;
        let span = field
            .attrs
            .iter()
            .filter(|attr| is_own(attr))
            .map(|attr| attr.bracket_token.span.span())
            .reduce(|span, other| span.join(other).unwrap_or(span))
            .unwrap_or_else(|| {
                let span = field.ty.span();
                field.ident.as_ref().map_or(span, |ident| {
                    span.join(ident.span()).unwrap_or(ident.span())
                })
            });
        span!(span);

        if context.has_object
            && let Some(span) = args.general.attrs.span()
        {
            // The user has declared the fields of the object, so there is no generated field to
            // put the attributes on.
            return Err(Error::new(
                span,
                "`attrs` cannot be used when `object` is specified",
            ));
        }

        let member = {
            let [mut subject, mut object] = [index, position].map(|index| {
                field.ident.clone().map(Member::from).unwrap_or_else(|| {
                    Index {
                        index: index as u32,
                        span,
                    }
                    .into()
                })
            });
            if let Some(name) = &args.general.name {
                let Some(ident) = &field.ident else {
                    return Err(Error::new(
                        name.span(),
                        "`name` attribute cannot be used on unnamed fields",
                    ));
                };
                // `name` is the name of the field in the other struct, not in the annotated
                // one.
                let ident = format::<Ident>(name, ident)?;
                match context.side {
                    Side::Subject => {
                        object = ident.clone().into();
                        field.ident = Some(ident);
                    }
                    Side::Object => subject = ident.into(),
                }
            }
            Sides { subject, object }
        };

        let skip = args.skip.is_present();
        let wrapped = !args.flatten.is_present();
        // The type that the user has declared, without the `Option` around it. Such an `Option`
        // is only there if the annotated struct is the object, because the user then declares
        // its fields as `Option<Value>`.
        let Declared = match context.side {
            Side::Object if wrapped && !skip => {
                let (Type, krate) = (&field.ty, &context.krate);
                pq! { <#Type as #krate::__private::Optional>::Value }
            }
            _ => field.ty.clone(),
        };
        // `nest` and `as` are the type of the field in the other struct.
        let Nest = match args.nest {
            Some(nest) => {
                let (krate, span) = (&context.krate, nest.span());
                Some(match nest.into_inner() {
                    Override::Explicit(Nest) => {
                        Type::Path(Nest.format(context.ident, &context.SelfType)?)
                    }
                    Override::Inherit => context.side.pick(
                        pqs! { span => <#Declared as #krate::__private::Subject>::Object },
                        pqs! { span => <#Declared as #krate::__private::Object>::Subject },
                    ),
                })
            }
            None => None,
        };
        let Converted = args
            .r#as
            .map(|Converted| Converted.format(context.ident, &context.SelfType))
            .transpose()?;
        let Sides {
            subject: Type,
            object: Object,
        } = context.side.place(
            Declared.clone(),
            match Nest.as_ref().or(Converted.as_ref()) {
                Some(Written) => Written.clone(),
                None => Declared,
            },
        );
        // From here on, `field` is changed into the declaration of the field in the object. If
        // the annotated struct is the object, its type is already correct.
        if context.side == Side::Subject {
            field.ty = if wrapped {
                pq! { Option<#Object> }
            } else {
                Object.clone()
            };
        }
        let traits = Traits {
            krate: context.krate.clone(),
            index,
            has_lifetimes: contains(q! { #Type #Object }, is_lifetime),
            span,
        };
        let value = match (Nest, Converted) {
            (Some(_), _) => Value::Nested(Box::new(Object)),
            // If `with` does not contain a function for a direction, the conversion uses
            // `From`, or `TryFrom` for a `try_from` without a value.
            (None, Some(_)) => {
                let with = args.with.map(KeyedValue::into_inner).unwrap_or_default();
                // `from` and `try_from` return the type of the annotated field, and `into` and
                // `try_into` return that of the other struct. `place` turns this into the
                // functions that return the type in the subject and the type in the object.
                let side = context.side;
                let fallible = side.place(with.try_from, with.try_into);
                // A function that returns the type in the object is for downgrading, which
                // cannot fail.
                if let Some(rejected) = fallible.object {
                    return Err(Error::new(
                        rejected.span(),
                        format!(
                            "`{}` would make downgrading fallible; \
                             only the conversion into the subject can fail",
                            side.place("try_from", "try_into").object
                        ),
                    ));
                }
                let functions = side.place(with.from, with.into);
                let (fallible, upgrade) = match fallible.subject {
                    Some(function) => (true, function.into_inner().explicit()),
                    None => (false, functions.subject),
                };
                Value::Converted(Box::new(Conversion {
                    downgrade: functions.object.unwrap_or_else(|| {
                        let mut from = traits.bounded_function(
                            &Object,
                            pq! { ::core::convert::From<#Type> },
                            "from",
                        );
                        // If the user has not written any function, there has to be a `From`
                        // for both directions, and the compiler reports an error at the field
                        // if one is missing. If the user has written the conversion into the
                        // subject, the other direction is optional. The bound then gets a
                        // `for<'v>`, so that a missing `From` is no error, and the subject just
                        // does not implement `Downgrade`. See `Hidden::binder`.
                        if fallible || upgrade.is_some() {
                            let binder = context.binder;
                            from.bounds = from
                                .bounds
                                .into_iter()
                                .map(|bound| pq! { for<#binder> #bound })
                                .collect();
                        }
                        from
                    }),
                    upgrade: upgrade.unwrap_or_else(|| {
                        let mut from = if fallible {
                            let krate = located_at(&traits.krate, span);
                            let TryFrom = q! { #krate::__private::field::TryFrom<#index, #Object> };
                            Bounded {
                                bounds: vec![pq! { #Type: #TryFrom }],
                                code: pq! { <#Type as #TryFrom>::__optionize_try_from },
                            }
                        } else {
                            traits.bounded_function(
                                &Type,
                                pq! { ::core::convert::From<#Object> },
                                "from",
                            )
                        };
                        // If the object is borrowed, `value` is a reference. A function of the
                        // user gets this reference, so that its result can borrow from the
                        // object. `From` and `TryFrom` need the value itself, so clone it.
                        if let Ownership::Borrowed { .. } = context.ownership {
                            let clone = traits.bounded_function(
                                &Object,
                                pq! { ::core::clone::Clone },
                                "clone",
                            );
                            from.bounds.extend(clone.bounds);
                            let (convert, clone) = (from.code, clone.code);
                            from.code = pq! { |value| #convert(#clone(value)) };
                        }
                        from
                    }),
                    fallible,
                    eq: with.eq,
                    Object,
                }))
            }
            (None, None) => Value::Plain,
        };
        // This has to happen before `inherit` changes the attributes of the field into those that
        // it has in the object.
        let lints = lints(&field.attrs).collect();
        inherit(
            &mut field.attrs,
            // First apply `wrapped(attrs(...))` of the struct, and then `attrs(...)` of the
            // field, which selects from the result.
            wrapped
                .then_some(&context.attrs)
                .into_iter()
                .chain([&args.general.attrs]),
            context.side == Side::Subject,
        );

        Ok((
            Self {
                local: format_ident!(
                    "v_{}",
                    member.subject.to_string(),
                    span = Span::mixed_site()
                ),
                member,
                managed: (!skip).then_some(Managed { wrapped, value }),
                default: match args.default {
                    // Only upgrading uses the default, and `partial` disables upgrading.
                    Some(default) if !context.upgradable => {
                        return Err(Error::new(
                            default.span(),
                            "`default` cannot be used with `partial`",
                        ));
                    }
                    // The object always has a value for a flattened field.
                    None if !wrapped => None,
                    None if context.has_default => Some(DefaultValue::Struct),
                    None if !skip => None,
                    // The object never has a value for a skipped field, so there must be a
                    // default.
                    default => Some(DefaultValue::Field(traits.default(
                        &Type,
                        default.map_or(Override::Inherit, KeyedValue::into_inner),
                    ))),
                },
                Type,
                traits,
                lints,
                span,
            },
            field,
        ))
    }
}
