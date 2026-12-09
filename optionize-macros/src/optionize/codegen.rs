use darling::util::Override;
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident};
use syn::Type;

use super::args::FunctionArg;
use super::field::{DefaultRule, FieldIr, FieldStrategy, UpgradeConversion};
use super::utils::{member_to_string, span};

macro_rules! expand {
    ($target:expr => { $($field:ident $(: $bind:pat)?),* $(,)? }) => {
        let FieldIr {
            #[allow(unused_variables)]
            span,
            $(
                $field $(: $bind)?,
            )*
            ..
        } = $target;

        span!(*span);
    };
}

pub(super) struct View<'f> {
    pub(super) field: &'f FieldIr,
    pub(super) subject: bool,
}

impl ToTokens for View<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.field => { krate, ty, original, optionized, strategy, local } }
        let this = format_ident!("self", span = Span::mixed_site());
        let view = if self.subject {
            if let FieldStrategy::Optionize {
                nest: Some(nest), ..
            } = strategy
            {
                q! { Option::Some(<#ty as #krate::Schema<#ty, #nest>>::view(&#this.#original)) }
            } else {
                q! { Option::Some(&#this.#original) }
            }
        } else if matches!(
            strategy,
            FieldStrategy::Optionize {
                convert: Some(_),
                ..
            }
        ) {
            // The two sides hold different types, so the shared view cannot borrow
            // this field. The object reports an unknown baseline field.
            q! { Option::None }
        } else if let FieldStrategy::Optionize { wrap, nest, .. } = strategy {
            let view = if *wrap {
                q! { #this.#optionized.as_ref() }
            } else {
                q! { Option::Some(&#this.#optionized) }
            };
            if let Some(nest) = nest {
                q! { #view.map(<#nest as #krate::Schema<#ty>>::view) }
            } else {
                view
            }
        } else {
            q! { Option::None }
        };
        tokens.extend(q! { #local: #view, });
    }
}

pub(super) struct Retain<'f, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) baseline: &'i Ident,
    pub(super) remains: &'i Ident,
}

impl ToTokens for Retain<'_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.field => { krate, ty, optionized, strategy, index, local } }
        let FieldStrategy::Optionize {
            wrap,
            nest,
            convert,
            ..
        } = strategy
        else {
            return;
        };

        let this = format_ident!("self", span = Span::mixed_site());
        let baseline = self.baseline;
        let remains = self.remains;
        // A converted field has no comparable view entry; any stored update is kept.
        let retain = if convert.is_some() {
            if *wrap {
                q! { #remains |= #this.#optionized.is_some(); }
            } else {
                q! { #remains = true; }
            }
        } else {
            match (wrap, nest) {
                (true, None) => q! {
                    if let (Option::Some(value), Option::Some(baseline)) =
                        (#this.#optionized.as_ref(), #baseline.#local)
                        && #krate::__private::Equal::<#index>::equal(value, baseline)
                    {
                        #this.#optionized = Option::None;
                    }
                    #remains |= #this.#optionized.is_some();
                },
                (false, None) => q! {
                    #remains |= #baseline.#local.is_none_or(|baseline| {
                        !#krate::__private::Equal::<#index>::equal(&#this.#optionized, baseline)
                    });
                },
                (true, Some(nest)) => q! {
                    if let (Option::Some(value), Option::Some(baseline)) =
                        (#this.#optionized.as_mut(), #baseline.#local)
                        && !<#nest as #krate::Retain<#ty>>::retain_view(value, baseline)
                    {
                        #this.#optionized = Option::None;
                    }
                    #remains |= #this.#optionized.is_some();
                },
                (false, Some(nest)) => q! {
                    #remains |= #baseline.#local.is_none_or(|baseline| {
                        <#nest as #krate::Retain<#ty>>::retain_view(&mut #this.#optionized, baseline)
                    });
                },
            }
        };
        tokens.extend(retain);
    }
}

pub(super) struct Optionize<'f, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) subject: &'i Ident,
}

impl ToTokens for Optionize<'_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! {
            self.field => {
                krate,
                ty,
                original,
                optionized,
                strategy,
            }
        }

        let FieldStrategy::Optionize {
            wrap,
            nest,
            convert,
            ..
        } = strategy
        else {
            return;
        };

        let subject = self.subject;
        let optionize = if let Some(nest) = nest {
            q! { <#nest as #krate::PartialOptionized<#ty>>::optionize(#subject.#original) }
        } else if let Some(convert) = convert {
            Convert {
                span: self.field.span,
                function: convert.downgrade.as_ref(),
                from: ty,
                into: &convert.ty,
                value: q! { #subject.#original },
            }
            .into_token_stream()
        } else {
            q! { #subject.#original }
        };
        let optionize = if *wrap {
            q! { Option::Some(#optionize) }
        } else {
            optionize
        };

        tokens.extend(q! { #optionized: #optionize, });
    }
}

pub(super) struct Patch<'f, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) subject: &'i Ident,
}

impl ToTokens for Patch<'_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! {
            self.field => {
                krate,
                ty,
                original,
                optionized,
                strategy,
            }
        }
        let FieldStrategy::Optionize {
            wrap,
            nest,
            convert,
            ..
        } = strategy
        else {
            return;
        };

        let this = format_ident!("self", span = Span::mixed_site());
        let subject = self.subject;
        let patch = if *wrap {
            q! { v }
        } else {
            q! { #this.#optionized }
        };
        let patch = if let Some(convert) = convert {
            // Only objects that cannot fail to patch use this generator.
            let UpgradeConversion::Infallible(function) = &convert.upgrade else {
                unreachable!("a fallible conversion makes the object fallible to patch");
            };
            Convert {
                span: self.field.span,
                function: function.as_ref(),
                from: &convert.ty,
                into: ty,
                value: patch,
            }
            .into_token_stream()
        } else {
            patch
        };
        let patch = if let Some(nest) = nest {
            q! { <#nest as #krate::Patch<#ty>>::patch(#patch, &mut #subject.#original); }
        } else {
            q! { #subject.#original = #patch; }
        };
        let patch = if *wrap {
            q! {
                if let Option::Some(v) = #this.#optionized {
                    #patch
                }
            }
        } else {
            patch
        };

        tokens.extend(patch);
    }
}

pub(super) struct Merge<'f, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) other: &'i Ident,
}

impl ToTokens for Merge<'_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! {
            self.field => {
                krate,
                ty,
                optionized,
                strategy,
            }
        }
        let FieldStrategy::Optionize { wrap, nest, .. } = strategy else {
            return;
        };

        let this = format_ident!("self", span = Span::mixed_site());
        let other = self.other;
        let merge = match (wrap, nest) {
            (true, Some(nest)) => q! {
                match (&mut #this.#optionized, #other.#optionized) {
                    (Option::Some(this), Option::Some(other)) => <#nest as #krate::PartialOptionized<#ty>>::merge(this, other),
                    (Option::None, Option::Some(other)) => #this.#optionized = Option::Some(other),
                    _ => {}
                }
            },
            (true, None) => q! {
                if Option::is_some(&#other.#optionized) {
                    #this.#optionized = #other.#optionized;
                }
            },
            (false, Some(nest)) => q! {
                <#nest as #krate::PartialOptionized<#ty>>::merge(&mut #this.#optionized, #other.#optionized);
            },
            (false, None) => q! {
                #this.#optionized = #other.#optionized;
            },
        };

        tokens.extend(merge);
    }
}

/// The `FieldInfo` naming a field in the errors it causes.
fn field_info(field: &FieldIr) -> TokenStream {
    expand! { field => { krate, original, optionized } }
    let original = member_to_string(original);
    let optionized = member_to_string(optionized);

    if original == optionized {
        q! { #krate::FieldInfo::Identical(#original) }
    } else {
        q! { #krate::FieldInfo::Renamed { original: #original, optionized: #optionized } }
    }
}

/// Records the failures of a nested object as errors of its field.
fn extend_nested(
    field: &FieldIr,
    info: &TokenStream,
    errors: &Ident,
    source: &Ident,
) -> TokenStream {
    expand! { field => { krate } }
    let field = field_info(field);
    q! {
        #errors.extend(::core::iter::IntoIterator::into_iter(#source).map(|e| #krate::Error::Nested {
            ty: #info,
            field: #field,
            source: #krate::__private::alloc::boxed::Box::new(e) as _,
        }));
    }
}

pub(super) struct Validate<'f, 't, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) info: &'t TokenStream,
    pub(super) failed: &'i Ident,
    pub(super) errors: &'i Ident,
}

impl ToTokens for Validate<'_, '_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! {
            self.field => {
                krate,
                ty,
                optionized,
                strategy,
                local,
                default,
            }
        }
        let FieldStrategy::Optionize { wrap, nest, .. } = strategy else {
            return;
        };
        if (!*wrap || default.is_some()) && nest.is_none() {
            return;
        }

        let field = field_info(self.field);

        let this = format_ident!("self", span = Span::mixed_site());
        let info = self.info;
        let failed = self.failed;
        let errors = self.errors;
        let validate = nest.as_ref().map(|nest| {
            let value = if *wrap {
                q! { #local }
            } else {
                q! { &#this.#optionized }
            };
            let error = format_ident!("error", span = Span::mixed_site());
            let extend = extend_nested(self.field, info, errors, &error);
            q! {
                if let ::core::result::Result::Err(#error) = <#nest as #krate::Optionized<#ty>>::validate(#value) {
                    #failed = true;
                    #extend
                }
            }
        });

        let validate = if *wrap {
            let missing = default.is_none().then(|| {
                q! {
                    else {
                        #failed = true;
                        #errors.push(#krate::Error::Missing {
                            ty: #info,
                            field: #field,
                        });
                    }
                }
            });
            q! {
                if let Option::Some(#local) = &#this.#optionized {
                    #validate
                }
                #missing
            }
        } else {
            q! { #validate }
        };

        tokens.extend(validate);
    }
}

pub(super) struct Upgrade<'f, 't, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) info: &'t TokenStream,
    pub(super) errors: &'i Ident,
}

impl ToTokens for Upgrade<'_, '_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.field => { krate, ty, optionized, strategy, local, default } }
        let FieldStrategy::Optionize {
            wrap,
            nest,
            convert,
            ..
        } = strategy
        else {
            return;
        };
        let this = format_ident!("self", span = Span::mixed_site());
        let value = if *wrap {
            q! { value }
        } else {
            q! { #this.#optionized }
        };
        let value = if let Some(nest) = nest {
            // A default callback can change a sibling's shared interior state, so
            // a child can fail here after it validated. Collect its errors like
            // `validate` does and let the other fields report theirs.
            let error = format_ident!("error", span = Span::mixed_site());
            let extend = extend_nested(self.field, self.info, self.errors, &error);
            q! {
                match <#nest as #krate::Optionized<#ty>>::upgrade(#value) {
                    ::core::result::Result::Ok(value) => Option::Some(value),
                    ::core::result::Result::Err(#error) => {
                        #extend
                        Option::None
                    }
                }
            }
        } else {
            value
        };
        let value = if let Some(convert) = convert {
            match &convert.upgrade {
                UpgradeConversion::Infallible(function) => Convert {
                    span: self.field.span,
                    function: function.as_ref(),
                    from: &convert.ty,
                    into: ty,
                    value,
                }
                .into_token_stream(),
                UpgradeConversion::Fallible(function) => TryConvert {
                    field: self.field,
                    function,
                    from: &convert.ty,
                    value,
                    info: self.info,
                    errors: self.errors,
                }
                .into_token_stream(),
            }
        } else {
            value
        };
        let value = if *wrap {
            let missing = if default.is_some() {
                // Defaults were prepared before moving any field from self.
                let default = q! { #local.expect("missing field default was prepared") };
                // A failable field is an `Option` here, so its default is wrapped to match.
                if self.field.can_fail() {
                    q! { Option::Some(#default) }
                } else {
                    default
                }
            } else {
                q! { unreachable!("validated field is missing") }
            };
            q! {
                match #this.#optionized {
                    Option::Some(value) => #value,
                    Option::None => #missing,
                }
            }
        } else {
            value
        };
        tokens.extend(q! { let #local = #value; });
    }
}

/// The nested object's and converted value's failures while staging a patch,
/// collected like `Upgrade` does, with every field still staged.
pub(super) struct Stage<'f, 't, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) info: &'t TokenStream,
    pub(super) errors: &'i Ident,
}

impl ToTokens for Stage<'_, '_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.field => { krate, ty, optionized, strategy, local } }
        let FieldStrategy::Optionize {
            wrap,
            nest,
            convert,
        } = strategy
        else {
            return;
        };
        let this = format_ident!("self", span = Span::mixed_site());
        let value = if *wrap {
            q! { value }
        } else {
            q! { #this.#optionized }
        };
        let staged = match (nest, convert) {
            (Some(nest), _) => {
                let error = format_ident!("error", span = Span::mixed_site());
                let extend = extend_nested(self.field, self.info, self.errors, &error);
                q! {
                    match <#nest as #krate::TryPatch<#ty>>::stage(#value) {
                        ::core::result::Result::Ok(value) => Option::Some(value),
                        ::core::result::Result::Err(#error) => {
                            #extend
                            Option::None
                        }
                    }
                }
            }
            (None, None) => value,
            (None, Some(convert)) => match &convert.upgrade {
                UpgradeConversion::Infallible(function) => Convert {
                    span: self.field.span,
                    function: function.as_ref(),
                    from: &convert.ty,
                    into: ty,
                    value,
                }
                .into_token_stream(),
                UpgradeConversion::Fallible(function) => TryConvert {
                    field: self.field,
                    function,
                    from: &convert.ty,
                    value,
                    info: self.info,
                    errors: self.errors,
                }
                .into_token_stream(),
            },
        };
        // A failed field is `None`, and so is an absent one when it is wrapped,
        // hence the extra layer for it; `Finish` removes it.
        let staged = match (*wrap, self.field.can_fail()) {
            (true, true) => q! {
                match #this.#optionized {
                    Option::Some(value) => Option::map(#staged, Option::Some),
                    Option::None => Option::Some(Option::None),
                }
            },
            (true, false) => q! {
                match #this.#optionized {
                    Option::Some(value) => Option::Some(#staged),
                    Option::None => Option::None,
                }
            },
            (false, _) => staged,
        };
        tokens.extend(q! { let #local = #staged; });
    }
}

/// Unwraps the fields that can fail, once the errors are known empty.
pub(super) struct Finish<'f>(pub(super) &'f FieldIr);

impl ToTokens for Finish<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.0 => { local } }
        if !self.0.can_fail() {
            return;
        }
        tokens.extend(q! {
            let #local = match #local {
                Option::Some(value) => value,
                Option::None => unreachable!("a failed field was reported"),
            };
        });
    }
}

/// A staged field of the struct behind `TryPatch::Staged`.
pub(super) struct StagedTy<'f>(pub(super) &'f FieldIr);

impl ToTokens for StagedTy<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.0 => { krate, ty, strategy, local } }
        let FieldStrategy::Optionize { wrap, nest, .. } = strategy else {
            return;
        };
        let staged = match nest {
            Some(nest) => q! { <#nest as #krate::TryPatch<#ty>>::Staged },
            // A conversion happens while staging.
            None => q! { #ty },
        };
        tokens.extend(if *wrap {
            q! { #local: Option<#staged>, }
        } else {
            q! { #local: #staged, }
        });
    }
}

/// Writes a staged field into the subject; nothing here can fail.
pub(super) struct Apply<'f, 'i> {
    pub(super) field: &'f FieldIr,
    pub(super) subject: &'i Ident,
}

impl ToTokens for Apply<'_, '_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.field => { krate, ty, original, strategy, local } }
        let FieldStrategy::Optionize { wrap, nest, .. } = strategy else {
            return;
        };
        let subject = self.subject;
        let value = if *wrap {
            q! { value }
        } else {
            q! { #local }
        };
        let apply = match nest {
            Some(nest) => q! {
                <#nest as #krate::TryPatch<#ty>>::apply(#value, &mut #subject.#original);
            },
            None => q! { #subject.#original = #value; },
        };
        tokens.extend(if *wrap {
            q! {
                if let Option::Some(value) = #local {
                    #apply
                }
            }
        } else {
            apply
        });
    }
}

pub(super) struct FieldDefault<'f>(pub(super) &'f FieldIr);

impl ToTokens for FieldDefault<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        expand! { self.0 => { ty, optionized, strategy, local, default } }
        let Some(DefaultRule::Field(default)) = default else {
            return;
        };
        let default = match default {
            Override::Explicit(default) => q! { #default },
            Override::Inherit => q! { |_| <#ty as ::core::default::Default>::default() },
        };
        let this = format_ident!("self", span = Span::mixed_site());
        let value = q! {
            {
                let default: fn(&Self) -> #ty = #default;
                default(&#this)
            }
        };
        let value = if matches!(strategy, FieldStrategy::Skip) {
            value
        } else {
            q! { #this.#optionized.is_none().then(|| #value) }
        };
        tokens.extend(q! { let #local = #value; });
    }
}

/// The struct's `default`: the subject it returns is built at most once, when a
/// field relying on it is missing, and split into the values of those fields.
pub(super) struct StructDefault<'f> {
    pub(super) span: Span,
    pub(super) default: &'f Override<FunctionArg>,
    pub(super) subject: &'f TokenStream,
    pub(super) constructor: &'f TokenStream,
    pub(super) fields: &'f [FieldIr],
}

impl ToTokens for StructDefault<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            span,
            default,
            subject,
            constructor,
            fields,
        } = self;
        span!(*span);
        let default = match default {
            Override::Explicit(default) => q! { #default },
            Override::Inherit => q! { |_| <#subject as ::core::default::Default>::default() },
        };
        let fields = fields
            .iter()
            .filter(|field| matches!(field.default, Some(DefaultRule::Struct)))
            .collect::<Vec<_>>();
        if fields.is_empty() {
            // Nothing relies on the function, but it is still checked.
            tokens.extend(q! { let _: fn(&Self) -> #subject = #default; });
            return;
        }

        let this = format_ident!("self", span = Span::mixed_site());
        let skipped = fields
            .iter()
            .filter(|field| matches!(field.strategy, FieldStrategy::Skip))
            .map(|field| &field.local)
            .collect::<Vec<_>>();
        let missing = if skipped.is_empty() {
            let members = fields.iter().map(|field| &field.optionized);
            q! { #(#this.#members.is_none())||* }
        } else {
            // A skipped field is always missing.
            q! { true }
        };
        let members = fields.iter().map(|field| &field.original);
        let locals = fields.iter().map(|field| &field.local).collect::<Vec<_>>();
        let nones = fields.iter().map(|_| q! { Option::None });
        tokens.extend(q! {
            let (#(#locals,)*) = if #missing {
                let default: fn(&Self) -> #subject = #default;
                let #constructor { #(#members: #locals,)* .. } = default(&#this);
                (#(Option::Some(#locals),)*)
            } else {
                (#(#nones,)*)
            };
            #(let #skipped = #skipped.expect("missing field default was prepared");)*
        });
    }
}

/// A converted value: the `with` function applied to it, or `Into` without one.
pub(super) struct Convert<'f> {
    pub(super) span: Span,
    pub(super) function: Option<&'f FunctionArg>,
    pub(super) from: &'f Type,
    pub(super) into: &'f Type,
    pub(super) value: TokenStream,
}

impl ToTokens for Convert<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            span,
            function,
            from,
            into,
            value,
        } = self;
        span!(*span);
        tokens.extend(match function {
            // Coercing to a function pointer gives an untyped closure parameter
            // its type, and accepts a function path as well.
            Some(function) => {
                let convert = format_ident!("convert", span = Span::mixed_site());
                q! {
                    {
                        let #convert: fn(#from) -> #into = #function;
                        #convert(#value)
                    }
                }
            }
            None => q! { ::core::convert::Into::into(#value) },
        });
    }
}

/// A fallible conversion: the `try_from` / `try_into` function, or `TryFrom`
/// without one. It yields an `Option`, recording an error for `None`.
pub(super) struct TryConvert<'f> {
    pub(super) field: &'f FieldIr,
    pub(super) function: &'f Override<FunctionArg>,
    pub(super) from: &'f Type,
    pub(super) value: TokenStream,
    pub(super) info: &'f TokenStream,
    pub(super) errors: &'f Ident,
}

impl ToTokens for TryConvert<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            field,
            function,
            from,
            value,
            info,
            errors,
        } = self;
        expand! { field => { krate, ty } }
        let field = field_info(field);
        let convert = match function {
            // The error type is inferred from the function; boxing below checks
            // its bounds.
            Override::Explicit(function) => {
                let convert = format_ident!("convert", span = Span::mixed_site());
                q! {
                    {
                        let #convert: fn(#from) -> ::core::result::Result<#ty, _> = #function;
                        #convert(#value)
                    }
                }
            }
            Override::Inherit => q! { <#ty as ::core::convert::TryFrom<#from>>::try_from(#value) },
        };
        tokens.extend(q! {
            match #convert {
                ::core::result::Result::Ok(value) => Option::Some(value),
                ::core::result::Result::Err(e) => {
                    #errors.push(#krate::Error::Convert {
                        ty: #info,
                        field: #field,
                        source: #krate::__private::alloc::boxed::Box::new(e) as _,
                    });
                    Option::None
                }
            }
        });
    }
}
