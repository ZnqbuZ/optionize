//! Reads the annotated struct and its options into a [`Mapping`]. The implementations are then
//! generated from that.

mod field;
mod ownership;
mod side;
mod traits;

use darling::FromAttributes;
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident};
use std::collections::HashSet;
use std::iter;
use std::mem::take;
use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::token::{Brace, Paren};
use syn::{
    Data, DeriveInput, Error, Expr, Fields, FieldsNamed, FieldsUnnamed, Generics, Index, Lifetime,
    Result, Type, TypePath, parse2,
};

use super::args::{FieldArgs, KeyedValue, MarkedArgs, StructArgs, TypeArg, inherit};
use super::common::{Bounded, Crate, Errors, lints, pqs, qs};
use super::utils::{is_deprecated, replace_self, span};

pub use field::{Context, DefaultValue, FieldIr, Managed, Value};
pub use ownership::Ownership;
pub use side::{Side, Sides};
pub use traits::Traits;

/// Everything that is necessary to generate the implementations.
pub struct Mapping {
    pub krate: Crate,
    /// The span of the whole struct. Errors in generated code point here, unless the code
    /// belongs to a field.
    pub span: Span,
    pub types: Types,
    pub params: Params,
    /// Whether the annotated struct is the subject or the object.
    pub side: Side,
    /// Whether a parent can nest the struct with `nest` alone, without the type on the other
    /// side. This is the case if the macro declares the struct.
    pub nestable: Sides<bool>,
    pub ownership: Ownership,
    pub fields: Vec<FieldIr>,
    pub hidden: Hidden,
    /// The part of a struct literal that sets the `PhantomData` field in the object, such as
    /// `_marker: PhantomData,`. The object only has this field with the option `marked`.
    pub marker: Option<TokenStream>,
    /// Whether the object implements `Upgrade`, which it does unless there is `partial`.
    pub upgradable: bool,
    /// The function in the option `default` of the struct.
    pub default: Option<KeyedValue<Bounded<Expr>>>,
    /// The declaration of the annotated struct, and that of the object if the macro generates
    /// one.
    pub declarations: TokenStream,
    /// The attributes on the struct that set lint levels. They also apply to the
    /// implementations.
    pub lints: Vec<TokenStream>,
    /// Whether the implementations get an `#[allow(deprecated)]`.
    pub allow_deprecated: bool,
}

pub struct Types {
    pub Subject: TokenStream,
    pub Object: TokenStream,
    /// The type from which patching and upgrading take the values: the object, or a reference
    /// to it if it is borrowed. `TryPatch`, `Patch`, and `Upgrade` are implemented for it.
    pub Source: TokenStream,
}

/// The generic parameters of the implementations.
pub struct Params {
    /// The parameters of the struct, for implementations that do not mention [`Types::Source`].
    pub base: Generics,
    /// The parameters for implementations that mention [`Types::Source`]. If that is a
    /// reference, its lifetime is one of them, even if the struct does not have it as a
    /// parameter.
    pub source: Generics,
}

/// Names in the generated code that the user can see, or that could conflict with those of the
/// user. None of them is an identifier that the user has written.
pub struct Hidden {
    /// The struct that `TryPatch::stage` returns.
    pub Staged: Ident,
    /// The type parameter of `validate` and `upgrade`, for calls such as
    /// `patch.upgrade::<Config>()`.
    pub _Subject: Ident,
    /// The type parameter of `downgrade`, for calls such as
    /// `config.downgrade::<ConfigOptional>()`.
    pub _Object: Ident,
    /// The lifetime `'v` in bounds such as `for<'v> Child: Patch<..>`, which do not use it.
    ///
    /// It changes what happens if the bound does not hold. If the compiler sees that
    /// `Child: Patch<..>` does not hold, it reports an error at the implementation. With
    /// `for<'v>`, it does not check the bound there, but only where the implementation is used.
    /// The struct then does not implement the trait, and everything else compiles.
    pub binder: Lifetime,
}

impl Mapping {
    /// Reads the options of the struct and its fields.
    pub fn new(krate: &Crate, input: TokenStream) -> Result<Self> {
        let mut errors = Errors::default();
        let declared = parse2::<DeriveInput>(input)?;
        let span = declared.span();
        span!(span);

        let SelfType = {
            let ident = &declared.ident;
            let (_, type_generics, _) = declared.generics.split_for_impl();
            let type_generics = type_generics.as_turbofish();
            q! { #ident #type_generics }
        };
        let input = replace_self(&declared, &SelfType)?;

        let args = StructArgs::from_attributes(&input.attrs).map_err(|error| {
            // The options of the fields cannot be used without those of the struct. Read them
            // nevertheless, in order to report the errors in them as well.
            let Data::Struct(data) = &input.data else {
                return error;
            };
            darling::Error::multiple(
                iter::once(error)
                    .chain(
                        data.fields
                            .iter()
                            .filter_map(|field| FieldArgs::from_attributes(&field.attrs).err()),
                    )
                    .collect(),
            )
        })?;
        let side = match args.subject {
            Some(_) => Side::Object,
            None => Side::Subject,
        };

        let ident = &input.ident;
        let Subject = match args.subject {
            Some(Subject) => Subject.format(ident, &SelfType)?.into_token_stream(),
            None => SelfType.clone(),
        };

        // The declaration of the object. It starts as a copy of the annotated struct and is
        // changed below. If the user has declared the object elsewhere, it is not part of the
        // output.
        let mut item = input.clone();
        inherit(
            &mut item.attrs,
            [&args.general.attrs],
            side == Side::Subject,
        );
        let has_object = args.object.is_some();
        let generated = side == Side::Subject && !has_object;
        let (Object, borrow) = match side {
            Side::Object => (SelfType.clone(), None),
            Side::Subject => {
                let Object = args
                    .object
                    .unwrap_or_else(|| {
                        TypeArg::Pattern(
                            args.general
                                .name
                                .unwrap_or_else(|| pqs! { ident.span() => "{}Optional" }),
                        )
                    })
                    .format(ident, &SelfType)?;
                let (Object, borrow) = match Object {
                    Type::Reference(Reference) => {
                        if let Some(mutable) = Reference.mutability {
                            errors.push(Error::new(
                                mutable.span,
                                "a borrowed object cannot be mutable",
                            ));
                        }
                        (Reference.elem.into_token_stream(), Some(Reference.lifetime))
                    }
                    Object => (Object.into_token_stream(), None),
                };
                (
                    if generated {
                        item.ident = parse2(Object)?;
                        let ident = &item.ident;
                        let (_, type_generics, _) = item.generics.split_for_impl();
                        q! { #ident #type_generics }
                    } else {
                        parse2::<TypePath>(Object)?.into_token_stream()
                    },
                    borrow,
                )
            }
        };

        let (ownership, hidden) = {
            // All words that the user has written. Words in strings count as well, since a
            // string can contain a type, in which `{}` stands for the name of the struct. It
            // does no harm that some of the words are no identifiers.
            let taken = q! { #input #Subject #Object }
                .to_string()
                .replace("{}", &ident.unraw().to_string());
            let taken = taken
                .split(|char: char| !(char.is_ascii_alphanumeric() || char == '_'))
                .collect::<HashSet<_>>();
            // Returns `name`, with a number at the end if the user has already used it.
            let unused_ident = |name: &str| {
                let (mut ident, mut i) = (name.to_owned(), 0);
                while taken.contains(&*ident) {
                    ident = format!("{name}{i:X}");
                    i += 1;
                }
                format_ident!("{ident}", span = Span::mixed_site())
            };
            let unused_lifetime = |name: &str| {
                let ident = unused_ident(name);
                Lifetime::new(&format!("'{ident}"), ident.span())
            };
            (
                match borrow {
                    None => Ownership::Owned,
                    Some(Some(lifetime)) => Ownership::Borrowed {
                        declared: item
                            .generics
                            .lifetimes()
                            .any(|param| param.lifetime == lifetime),
                        lifetime,
                    },
                    // For an `&` without a lifetime, the implementations declare a new one.
                    Some(None) => Ownership::Borrowed {
                        lifetime: unused_lifetime("o"),
                        declared: false,
                    },
                },
                Hidden {
                    Staged: unused_ident(&format!("__{}OptionizeStaged", ident.unraw())),
                    _Subject: unused_ident("_Subject"),
                    _Object: unused_ident("_Object"),
                    binder: unused_lifetime("v"),
                },
            )
        };

        let Data::Struct(data) = &mut item.data else {
            return Err(Error::new(
                span,
                "`optionized` can only be applied to structs",
            ));
        };
        let upgradable = !args.partial.is_present();
        let fields = {
            let context = Context {
                krate,
                ident,
                ownership: &ownership,
                binder: &hidden.binder,
                SelfType,
                upgradable,
                has_object,
                has_default: args.default.is_some(),
                side,
                attrs: args
                    .wrapped
                    .map_or_else(Default::default, |wrapped| wrapped.into_inner().attrs),
            };
            let fields = match &mut data.fields {
                Fields::Named(fields) => &mut fields.named,
                Fields::Unnamed(fields) => &mut fields.unnamed,
                Fields::Unit => &mut Default::default(),
            };
            let mut read = Vec::new();
            for (index, field) in take(fields).into_iter().enumerate() {
                if let Some((ir, field)) =
                    errors.handle(FieldIr::new(field, index, fields.len(), &context))
                {
                    // The object does not have the field if it is skipped.
                    if ir.managed.is_some() {
                        fields.push(field);
                    }
                    read.push(ir);
                }
            }
            read
        };
        // `marked` adds a `PhantomData` to the object, which uses all generic parameters of the
        // subject.
        let marker = args.marked.and_then(|marked| {
            let span = marked.span();
            let MarkedArgs { name, attrs } = marked.into_inner().unwrap_or_default();
            let ident = match (&data.fields, name) {
                (Fields::Named(fields), None) => {
                    let mut ident = format_ident!("_marker", span = span);
                    while fields
                        .named
                        .iter()
                        .filter_map(|field| field.ident.as_ref())
                        .any(|taken| taken.unraw() == ident)
                    {
                        ident = format_ident!("_{ident}");
                    }
                    Some(ident)
                }
                (Fields::Unnamed(_), Some(name)) => {
                    errors.push(Error::new(
                        name.span(),
                        "`name` attribute cannot be used on unnamed structs",
                    ));
                    return None;
                }
                (_, name) => name,
            };
            let attrs = {
                let mut all = vec![pqs! { span => #[doc(hidden)] }];
                inherit(&mut all, [&attrs], false);
                all
            };
            let (marker, field) = match ident {
                Some(ident) => (
                    qs! { ident.span() => #ident: ::core::marker::PhantomData, },
                    pqs! { span =>
                        #(#attrs)*
                        pub #ident: ::core::marker::PhantomData<fn() -> *const #Subject>
                    },
                ),
                None => {
                    let index = Index {
                        index: data.fields.len() as u32,
                        span,
                    };
                    (
                        qs! { span => #index: ::core::marker::PhantomData, },
                        pqs! { span =>
                            #(#attrs)*
                            pub ::core::marker::PhantomData<fn() -> *const #Subject>
                        },
                    )
                }
            };
            match &mut data.fields {
                Fields::Named(fields) => fields.named.push(field),
                Fields::Unnamed(fields) => fields.unnamed.push(field),
                Fields::Unit => {
                    data.fields = if field.ident.is_some() {
                        Fields::Named(FieldsNamed {
                            brace_token: Brace(span),
                            named: [field].into_iter().collect(),
                        })
                    } else {
                        Fields::Unnamed(FieldsUnnamed {
                            paren_token: Paren(span),
                            unnamed: [field].into_iter().collect(),
                        })
                    };
                }
            }
            Some(marker)
        });

        errors.finish_with(Self {
            krate: krate.clone(),
            span,
            side,
            nestable: Sides {
                subject: side == Side::Subject,
                // The object can get another `#[optionized]` through `attrs(...)`. If that one
                // has a `subject = Other`, the object belongs to two subjects, but it can only
                // tell a parent one of them. This is `Other` then, because the other
                // `#[optionized]` does not know about this mapping, and implements the trait in
                // any case.
                object: !has_object
                    && !StructArgs::from_attributes(&item.attrs)
                        .is_ok_and(|args| args.subject.is_some()),
            },
            declarations: {
                // The subject keeps its attributes `#[optionize(...)]`, which `Helper` declares.
                // The object has none.
                let subject = (side == Side::Subject)
                    .then(|| q! { #[derive(#krate::__private::Helper)] #declared });
                let object = (!has_object).then_some(&item);
                q! { #subject #object }
            },
            // The generated code accesses every field. If one is deprecated, it needs
            // `allow(deprecated)`. But that is an error in a crate with `forbid(deprecated)`,
            // so it is only added if something is deprecated in the annotated struct or in the
            // object, where `attrs` may have added the attribute. If one of the two structs is
            // declared elsewhere, the macro cannot see its fields, and always adds it.
            allow_deprecated: !generated || has_deprecated(&input) || has_deprecated(&item),
            default: args.default.map(|default| {
                let traits = Traits {
                    krate: krate.clone(),
                    copy: None,
                    span: default.span(),
                };
                default.map(|default| traits.default(&Subject, default))
            }),
            types: Types {
                Source: ownership.apply_to_type(&Object),
                Subject,
                Object,
            },
            params: {
                let base = item.generics;
                let mut source = base.clone();
                if let Ownership::Borrowed {
                    lifetime,
                    declared: false,
                } = &ownership
                {
                    source.params.insert(0, pq! { #lifetime });
                }
                Params { base, source }
            },
            ownership,
            fields,
            hidden,
            marker,
            upgradable,
            lints: lints(&input.attrs).collect(),
        })
    }
}

fn has_deprecated(item: &DeriveInput) -> bool {
    item.attrs.iter().any(is_deprecated)
        || match &item.data {
            Data::Struct(data) => data
                .fields
                .iter()
                .flat_map(|field| &field.attrs)
                .any(is_deprecated),
            _ => false,
        }
}
