use darling::util::Override;
use darling::{Error, FromAttributes, Result};
use proc_macro2::{Ident, Span, TokenStream};
use quote::format_ident;
use std::mem::take;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::token::Comma;
use syn::{Field, Index, Member, Type, Visibility, WherePredicate};

use super::args::{FieldArgs, FunctionArg, Keyed, TypeArg, WithArgs};
use super::common::{Crate, ToStringExt as _, is_own};
use super::utils::{format, span};

/// One value for each side of the mapping.
pub(super) struct Sides<T> {
    pub(super) subject: T,
    pub(super) object: T,
}

/// Which side of the mapping the annotated struct is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    /// The struct is the subject; its object is generated or named by `object`.
    Forward,
    /// The struct is the object of the external `subject`.
    Reverse,
}

impl Direction {
    /// Places `annotated`, which belongs to the annotated struct, and `other`,
    /// which belongs to the opposite side, on their sides.
    pub(super) fn sides<T>(self, annotated: T, other: T) -> Sides<T> {
        match self {
            Self::Forward => Sides {
                subject: annotated,
                object: other,
            },
            Self::Reverse => Sides {
                subject: other,
                object: annotated,
            },
        }
    }
}

/// The struct options that decide how its fields are read.
pub(super) struct Options {
    pub(super) krate: Crate,
    pub(super) partial: bool,
    pub(super) upgradable: bool,
    /// Whether the struct has a `default`.
    pub(super) defaults: bool,
    pub(super) direction: Direction,
}

pub(super) struct FieldIr {
    /// The subject's type of the field; the object's is in `kind`.
    pub(super) ty: Type,
    pub(super) member: Sides<Member>,
    pub(super) kind: Kind,
    pub(super) default: Option<DefaultRule>,
    pub(super) visibility: Visibility,
    /// The position among the subject's fields, which keeps comparison bounds distinct.
    pub(super) index: usize,
    pub(super) span: Span,
    /// The local that holds the field's value while an impl builds the subject.
    pub(super) local: Ident,
}

pub(super) enum Kind {
    /// Absent from the object, and left untouched in the subject.
    Skipped,
    Managed(Managed),
}

pub(super) struct Managed {
    /// Whether the object wraps the field in an `Option`, unlike `flatten`.
    pub(super) wrapped: bool,
    pub(super) value: Value,
}

/// How the object holds the field's value.
pub(super) enum Value {
    /// As the subject's type.
    Plain,
    /// As the nested object of this type.
    Nested(Box<Type>),
    Converted(Box<Conversion>),
}

/// A field whose object holds another type, written with `as`.
pub(super) struct Conversion {
    /// The object's type of the field.
    pub(super) object: Type,
    /// From the subject's value to the object's; `From` without a function.
    pub(super) downgrade: Option<FunctionArg>,
    /// From the object's value to the subject's.
    pub(super) upgrade: UpgradeConversion,
}

pub(super) enum UpgradeConversion {
    /// `From`, or the `from` / `into` function.
    Infallible(Option<FunctionArg>),
    /// `TryFrom`, or the `try_from` / `try_into` function.
    Fallible(Override<FunctionArg>),
}

/// How upgrading fills a missing field.
pub(super) enum DefaultRule {
    /// The field's own `default`: its type's `Default`, or a callback.
    Field(Override<FunctionArg>),
    /// The struct's `default`, which fills the fields without their own.
    Struct,
}

impl Conversion {
    fn new(object: Type, with: WithArgs, direction: Direction) -> Result<Self> {
        // `with` names functions relative to the annotated field.
        let fallible = direction.sides(with.try_from, with.try_into);
        // Only the conversion into the subject may fail; downgrading cannot.
        if let Some(rejected) = fallible.object {
            let name = direction.sides("try_from", "try_into").object;
            return Err(Error::custom(format!(
                "`{name}` would make downgrading fallible; only the conversion into the subject can fail"
            ))
            .with_span(&rejected.span()));
        }
        let functions = direction.sides(with.from, with.into);
        Ok(Self {
            object,
            downgrade: functions.object,
            upgrade: match fallible.subject {
                Some(function) => UpgradeConversion::Fallible(function.into_inner()),
                None => UpgradeConversion::Infallible(functions.subject),
            },
        })
    }

    /// The function of a conversion into the subject that may fail.
    pub(super) fn fallible(&self) -> Option<&Override<FunctionArg>> {
        match &self.upgrade {
            UpgradeConversion::Fallible(function) => Some(function),
            UpgradeConversion::Infallible(_) => None,
        }
    }
}

impl FieldIr {
    pub(super) fn managed(&self) -> Option<&Managed> {
        match &self.kind {
            Kind::Managed(managed) => Some(managed),
            Kind::Skipped => None,
        }
    }

    /// The type of the nested object.
    pub(super) fn nest(&self) -> Option<&Type> {
        match &self.managed()?.value {
            Value::Nested(nest) => Some(nest.as_ref()),
            _ => None,
        }
    }

    pub(super) fn conversion(&self) -> Option<&Conversion> {
        match &self.managed()?.value {
            Value::Converted(conversion) => Some(conversion.as_ref()),
            _ => None,
        }
    }

    /// Whether upgrading or staging the field can fail, which makes its local an
    /// `Option`: a fallible conversion, or a nested object, which may fail as far
    /// as this macro can tell.
    pub(super) fn fallible(&self) -> bool {
        self.nest().is_some() || self.conversion().is_some_and(|it| it.fallible().is_some())
    }

    /// The type a borrowed object clones, since it cannot move it out: a plain
    /// value, or the object's value of a conversion without a function to lend
    /// it to.
    pub(super) fn cloned(&self) -> Option<&Type> {
        match &self.managed()?.value {
            Value::Plain => Some(&self.ty),
            Value::Nested(_) => None,
            Value::Converted(conversion) => match &conversion.upgrade {
                UpgradeConversion::Infallible(Some(_))
                | UpgradeConversion::Fallible(Override::Explicit(_)) => None,
                _ => Some(&conversion.object),
            },
        }
    }

    /// The `FieldInfo` naming the field in the errors it causes.
    pub(super) fn info(&self, krate: &Crate) -> TokenStream {
        let subject = self.member.subject.to_string();
        let object = self.member.object.to_string();
        span!(self.span);
        if subject == object {
            q! { #krate::FieldInfo::Identical(#subject) }
        } else {
            q! { #krate::FieldInfo::Renamed { original: #subject, optionized: #object } }
        }
    }

    /// The bounds every impl requires for this field.
    pub(super) fn bounds(&self, krate: &Crate) -> Vec<WherePredicate> {
        let (ty, span) = (&self.ty, self.span);
        span!(span);
        match self.managed().map(|managed| &managed.value) {
            // A direction without a function converts with `From`; a fallible one
            // uses `TryFrom`, which only the operations into the subject require.
            Some(Value::Converted(conversion)) => {
                let object = &conversion.object;
                let downgrade = conversion
                    .downgrade
                    .is_none()
                    .then(|| pq! { #object: ::core::convert::From<#ty> });
                let upgrade = matches!(conversion.upgrade, UpgradeConversion::Infallible(None))
                    .then(|| pq! { #ty: ::core::convert::From<#object> });
                downgrade.into_iter().chain(upgrade).collect()
            }
            Some(Value::Nested(nest)) => vec![
                pq! { #nest: #krate::Schema<#ty> },
                pq! { #nest: #krate::Optionize<#ty> },
                pq! { #nest: #krate::Merge<#ty> },
            ],
            _ => Vec::new(),
        }
    }

    /// Reads every field, and leaves in `fields` those the object keeps.
    pub(super) fn extract(
        fields: &mut Punctuated<Field, Comma>,
        options: &Options,
    ) -> Result<Vec<Self>> {
        let mut result = Vec::new();
        let mut errors = Error::accumulator();
        for (index, mut field) in take(fields).into_iter().enumerate() {
            let position = fields.len();
            if let Some(ir) = errors.handle(Self::new(&mut field, index, position, options)) {
                if ir.managed().is_some() {
                    fields.push(field);
                }
                result.push(ir);
            }
        }
        errors.finish_with(result)
    }

    /// Reads the field at `index` of the subject, which the object keeps at
    /// `position`, and rewrites it into the object's field.
    fn new(field: &mut Field, index: usize, position: usize, options: &Options) -> Result<Self> {
        let Options {
            krate,
            partial,
            upgradable,
            defaults,
            direction,
        } = options;
        let args = FieldArgs::from_attributes(&field.attrs)?;
        let span = {
            let span = field.ty.span();
            let span = field.ident.as_ref().map_or(span, |ident| {
                span.join(ident.span()).unwrap_or(ident.span())
            });
            field
                .attrs
                .iter()
                .filter(|attr| is_own(attr))
                .map(|attr| attr.bracket_token.span.span())
                .reduce(|span, other| span.join(other).unwrap_or(span))
                .unwrap_or(span)
        };
        span!(span);

        let member = {
            let at = |index: usize| {
                field.ident.clone().map(Member::from).unwrap_or_else(|| {
                    Index {
                        index: index as u32,
                        span,
                    }
                    .into()
                })
            };
            let mut member = Sides {
                subject: at(index),
                object: at(position),
            };
            if let Some(name) = &args.general.name {
                let Some(ident) = &field.ident else {
                    return Err(
                        Error::custom("`name` attribute cannot be used on unnamed fields")
                            .with_span(name),
                    );
                };
                // `name` renames the side opposite to the annotated struct.
                let ident = format::<Ident>(name, ident)?;
                match direction {
                    Direction::Forward => {
                        member.object = ident.clone().into();
                        field.ident = Some(ident);
                    }
                    Direction::Reverse => member.subject = ident.into(),
                }
            }
            member
        };

        let (ty, kind) = if args.skip.is_present() {
            if !partial {
                return Err(Error::custom(
                    "`skip` attribute is only allowed when `partial` is specified",
                )
                .with_span(&args.skip.span()));
            }
            (field.ty.clone(), Kind::Skipped)
        } else {
            let wrapped = !args.flatten.is_present();
            let nest = args.nest.map(TypeArg::parse).transpose()?.map(Type::Path);
            let converted = args.r#as.map(TypeArg::parse).transpose()?;
            // The annotated field declares its own side's type, which an external
            // object wraps in `Option` itself; `nest` and `as` name the other side's.
            let declared = match direction {
                Direction::Reverse if wrapped => {
                    let ty = &field.ty;
                    pq! { <#ty as #krate::__private::Optional>::Value }
                }
                _ => field.ty.clone(),
            };
            let written = nest.as_ref().or(converted.as_ref()).cloned();
            let Sides { subject, object } =
                direction.sides(declared.clone(), written.unwrap_or(declared));
            if *direction == Direction::Forward {
                field.ty = if wrapped {
                    pq! { Option<#object> }
                } else {
                    object.clone()
                };
            }
            let value = match (nest, converted) {
                (Some(_), _) => Value::Nested(Box::new(object)),
                (None, Some(_)) => {
                    let with = args.with.map(Keyed::into_inner).unwrap_or_default();
                    Value::Converted(Box::new(Conversion::new(object, with, *direction)?))
                }
                (None, None) => Value::Plain,
            };
            args.general.attrs.patch(&mut field.attrs);
            (subject, Kind::Managed(Managed { wrapped, value }))
        };

        let default = match args.default {
            // Only upgrading fills missing fields.
            Some(default) if !upgradable => {
                return Err(Error::custom(
                    "`default` requires `upgradable` when `partial` is specified",
                )
                .with_span(&default.span()));
            }
            Some(default) => Some(DefaultRule::Field(default.into_inner())),
            // A flattened field is never missing.
            None if matches!(&kind, Kind::Managed(managed) if !managed.wrapped) => None,
            None if *defaults => Some(DefaultRule::Struct),
            // A skipped field is always missing.
            None => matches!(kind, Kind::Skipped).then_some(DefaultRule::Field(Override::Inherit)),
        };

        Ok(Self {
            local: format_ident!(
                "v_{}",
                member.subject.to_string(),
                span = Span::mixed_site()
            ),
            ty,
            member,
            kind,
            default,
            visibility: field.vis.clone(),
            index,
            span,
        })
    }
}
