use darling::util::Override;
use darling::{Error, FromAttributes, Result};
use proc_macro2::{Ident, Span};
use quote::format_ident;
use std::mem::take;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::token::Comma;
use syn::{Field, Index, Member, Type, Visibility};

use super::args::{Crate, FieldArgs, FunctionArg, Keyed, TypeArg};
use super::utils::{format, is_optionize, member_to_string, span};

#[derive(Debug)]
pub(super) enum FieldStrategy {
    Skip,
    Optionize {
        wrap: bool,
        nest: Option<Box<Type>>,
        convert: Option<Box<Conversion>>,
    },
}

/// The object's type of a converted field, and the functions that replace
/// `Into` when converting between the subject and the object.
#[derive(Debug)]
pub(super) struct Conversion {
    pub(super) ty: Type,
    /// From the subject's value to the object's.
    pub(super) downgrade: Option<FunctionArg>,
    /// From the object's value to the subject's.
    pub(super) upgrade: UpgradeConversion,
}

/// How the object's value becomes the subject's, when patching or upgrading.
#[derive(Debug)]
pub(super) enum UpgradeConversion {
    /// `From`, or the `from` / `into` function.
    Infallible(Option<FunctionArg>),
    /// `TryFrom`, or the `try_from` / `try_into` function; it may fail.
    Fallible(Override<FunctionArg>),
}

/// How upgrading fills a missing field.
#[derive(Debug)]
pub(super) enum DefaultRule {
    /// The field's own `default`: its type's `Default`, or a callback.
    Field(Override<FunctionArg>),
    /// The struct's `default`, which fills the fields without their own.
    Struct,
}

pub(super) struct FieldIr {
    pub(super) krate: Crate,
    pub(super) ty: Type,
    pub(super) visibility: Visibility,
    pub(super) index: usize,
    pub(super) span: Span,
    pub(super) original: Member,
    pub(super) optionized: Member,
    pub(super) strategy: FieldStrategy,
    pub(super) default: Option<DefaultRule>,
    pub(super) local: Ident,
}

impl FieldIr {
    /// The function converting the object's value into the subject's when that
    /// conversion can fail.
    pub(super) fn try_convert(&self) -> Option<(&Conversion, &Override<FunctionArg>)> {
        match &self.strategy {
            FieldStrategy::Optionize {
                convert: Some(convert),
                ..
            } => match &convert.upgrade {
                UpgradeConversion::Fallible(function) => Some((convert, function)),
                UpgradeConversion::Infallible(_) => None,
            },
            _ => None,
        }
    }

    /// The type a borrowed object clones for this field, since it cannot move
    /// it out: a plain value, or the raw value of a conversion that has no
    /// function to take the borrow. Nested objects and skipped fields clone nothing.
    pub(super) fn cloned(&self) -> Option<&Type> {
        let FieldStrategy::Optionize {
            nest: None,
            convert,
            ..
        } = &self.strategy
        else {
            return None;
        };
        let Some(convert) = convert else {
            return Some(&self.ty);
        };
        match &convert.upgrade {
            UpgradeConversion::Infallible(Some(_))
            | UpgradeConversion::Fallible(Override::Explicit(_)) => None,
            _ => Some(&convert.ty),
        }
    }

    /// Whether upgrading or staging the field can fail, which makes its local an
    /// `Option`: a fallible conversion, or a nested object, which may fail as far
    /// as this macro can tell.
    pub(super) fn can_fail(&self) -> bool {
        self.try_convert().is_some()
            || matches!(
                self.strategy,
                FieldStrategy::Optionize { nest: Some(_), .. }
            )
    }

    pub(super) fn extract(
        fields: &mut Punctuated<Field, Comma>,
        krate: Crate,
        partial: bool,
        upgradable: bool,
        struct_default: bool,
        reverse: bool,
    ) -> Result<Vec<Self>> {
        let mut result = Vec::new();
        let mut errors = Error::accumulator();

        for (index, mut field) in take(fields).into_iter().enumerate() {
            let Some(args) = errors.handle(FieldArgs::from_attributes(&field.attrs)) else {
                continue;
            };
            let span = {
                let span = field.ty.span();
                let span = field.ident.as_ref().map_or(span, |ident| {
                    span.join(ident.span()).unwrap_or(ident.span())
                });
                field
                    .attrs
                    .iter()
                    .filter(|attr| is_optionize(attr))
                    .map(|attr| attr.bracket_token.span.span())
                    .reduce(|span, other| span.join(other).unwrap_or(span))
                    .unwrap_or(span)
            };
            span!(span);

            let (original, optionized) = {
                let member = |index| {
                    field.ident.clone().map(Into::into).unwrap_or_else(|| {
                        Index {
                            index: index as u32,
                            span,
                        }
                        .into()
                    })
                };
                let mut original = member(index);
                let mut optionized = member(fields.len());
                if let Some(name) = args.name.as_ref() {
                    let Some(ident) = field.ident.as_ref() else {
                        errors.push(
                            Error::custom("`name` attribute cannot be used on unnamed fields")
                                .with_span(name),
                        );
                        continue;
                    };
                    let Some(ident) = errors.handle(format::<Ident>(name, ident)) else {
                        continue;
                    };
                    if reverse {
                        original = ident.into();
                    } else {
                        optionized = ident.clone().into();
                        field.ident = Some(ident);
                    }
                }
                (original, optionized)
            };
            let ty = field.ty.clone();
            let (ty, strategy) = if args.skip.is_present() {
                if !partial {
                    errors.push(
                        Error::custom(
                            "`skip` attribute is only allowed when `partial` is specified",
                        )
                        .with_span(&args.skip.span()),
                    );
                    continue;
                }
                (ty, FieldStrategy::Skip)
            } else {
                let wrap = !args.flatten.is_present();
                let Some(nest) = errors.handle(args.nest.map(TypeArg::parse).transpose()) else {
                    continue;
                };
                let nest = nest.map(Type::Path);
                let Some(convert) = errors.handle(args.r#as.map(TypeArg::parse).transpose()) else {
                    continue;
                };
                // `ty` is the subject's field type in both directions; `convert`
                // additionally carries the object's field type when they differ.
                let (ty, nest, convert) = if reverse {
                    let ty = if wrap {
                        pq! { <#ty as #krate::__private::OptionField>::Value }
                    } else {
                        ty
                    };
                    match (nest, convert) {
                        (Some(nest), _) => (nest, Some(ty), None),
                        (None, Some(convert)) => (convert, None, Some(ty)),
                        (None, None) => (ty, None, None),
                    }
                } else {
                    field.ty = {
                        let ty = convert.as_ref().or(nest.as_ref()).unwrap_or(&ty);
                        if wrap {
                            pq! { Option<#ty> }
                        } else {
                            ty.clone()
                        }
                    };
                    (ty, nest, convert)
                };
                let with = args.with.map(Keyed::into_inner).unwrap_or_default();
                // Only the conversion into the subject may fail: downgrading
                // cannot, so the other direction's `try_` function is rejected.
                // Which one that is depends on `reverse`, known only here.
                let rejected = if reverse {
                    with.try_from
                        .as_ref()
                        .map(|keyed| ("try_from", keyed.span()))
                } else {
                    with.try_into
                        .as_ref()
                        .map(|keyed| ("try_into", keyed.span()))
                };
                if let Some((rejected, span)) = rejected {
                    errors.push(
                        Error::custom(format!(
                            "`{rejected}` would make downgrading fallible; only the conversion into the subject can fail"
                        ))
                        .with_span(&span),
                    );
                    continue;
                }
                // The functions are relative to the annotated field, which
                // belongs to the object when the subject is external.
                let (downgrade, upgrade) = if reverse {
                    (with.from, (with.into, with.try_into))
                } else {
                    (with.into, (with.from, with.try_from))
                };
                let convert = convert.map(|ty| {
                    Box::new(Conversion {
                        ty,
                        downgrade,
                        upgrade: match upgrade {
                            (_, Some(function)) => {
                                UpgradeConversion::Fallible(function.into_inner())
                            }
                            (function, None) => UpgradeConversion::Infallible(function),
                        },
                    })
                });
                args.general.attrs.patch(&mut field.attrs);
                (
                    ty,
                    FieldStrategy::Optionize {
                        wrap,
                        nest: nest.map(Box::new),
                        convert,
                    },
                )
            };
            if !upgradable && let Some(default) = &args.default {
                // Only upgrading fills missing fields.
                errors.push(
                    Error::custom("`default` requires `upgradable` when `partial` is specified")
                        .with_span(&default.span()),
                );
            }
            let default = match args.default {
                Some(default) => Some(DefaultRule::Field(default.into_inner())),
                // A flattened field is never missing.
                None if matches!(strategy, FieldStrategy::Optionize { wrap: false, .. }) => None,
                None if struct_default => Some(DefaultRule::Struct),
                // A skipped field is always missing.
                None => matches!(strategy, FieldStrategy::Skip)
                    .then_some(DefaultRule::Field(Override::Inherit)),
            };
            let ir = Self {
                krate: krate.clone(),
                ty,
                visibility: field.vis.clone(),
                index,
                span,
                local: format_ident!(
                    "v_{}",
                    member_to_string(&original),
                    span = Span::mixed_site()
                ),
                original,
                optionized,
                strategy,
                default,
            };
            if matches!(ir.strategy, FieldStrategy::Optionize { .. }) {
                fields.push(field);
            }
            result.push(ir);
        }

        errors.finish_with(result)
    }
}
