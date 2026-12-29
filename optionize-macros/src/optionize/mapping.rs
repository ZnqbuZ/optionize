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
    PathArguments, Result, Type, TypePath, WherePredicate, parse2,
};

use super::args::{FieldArgs, KeyedValue, MarkedArgs, StructArgs, TypeArg};
use super::common::{Bounded, Crate, Errors, pqs, qs};
use super::utils::{is_deprecated, span};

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
    pub ownership: Ownership,
    pub fields: Vec<FieldIr>,
    pub hidden: Hidden,
    /// The part of a struct literal that sets the `PhantomData` field in the object, such as
    /// `_marker: PhantomData,`. The object only has this field with the option `marked`.
    pub marker: Option<TokenStream>,
    /// Whether the object implements `Upgrade`, which it does unless there is `partial` without
    /// `upgradable`.
    pub upgradable: bool,
    /// The function in the option `default` of the struct.
    pub default: Option<KeyedValue<Bounded<Expr>>>,
    /// The declaration of the annotated struct, and that of the object if the macro generates
    /// one.
    pub declarations: TokenStream,
    /// Whether the implementations get an `#[allow(deprecated)]`.
    pub allow_deprecated: bool,
}

pub struct Types {
    pub Subject: TokenStream,
    /// The path of the subject in a struct literal, as in `Config { port }`.
    pub constructor: TokenStream,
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
    /// The parameters of the struct [`Hidden::View`]: its lifetime, and the parameters of the
    /// annotated struct.
    pub view: Generics,
}

/// Names in the generated code that the user can see, or that could conflict with those of the
/// user. None of them is an identifier that the user has written.
pub struct Hidden {
    /// The struct that `TryPatch::stage` returns.
    pub Staged: Ident,
    /// The struct that `Schema::view` returns. It has an `Option` with a reference for every
    /// field of the subject.
    pub View: Ident,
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
    ///
    /// It is also the lifetime of [`View`](Self::View).
    pub binder: Lifetime,
    /// The lifetime of `&self` in `Schema::view`.
    pub this: Lifetime,
}

impl Mapping {
    /// Reads the options of the struct and its fields.
    pub fn new(krate: &Crate, input: TokenStream) -> Result<Self> {
        let mut errors = Errors::default();
        let input = parse2::<DeriveInput>(input)?;
        let span = input.span();
        span!(span);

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
        let Own = {
            let (_, type_generics, _) = input.generics.split_for_impl();
            q! { #ident #type_generics }
        };
        let (Subject, constructor) = match args.subject {
            Some(Subject) => {
                let mut Subject = Subject.format(ident)?;
                // Upgrading creates the subject with a struct literal. The compiler does not
                // accept a qualified path there (E0658), but it does accept a type alias.
                if Subject.qself.is_some() {
                    return Err(Error::new(
                        Subject
                            .path
                            .segments
                            .last()
                            .map_or_else(|| Subject.span(), |segment| segment.ident.span()),
                        "`subject` cannot be a qualified path; name the struct or a type alias for it",
                    ));
                }
                let Type = Subject.to_token_stream();
                for segment in &mut Subject.path.segments {
                    if let PathArguments::AngleBracketed(arguments) = &mut segment.arguments {
                        arguments.colon2_token.get_or_insert_with(Default::default);
                    }
                }
                (Type, Subject.into_token_stream())
            }
            None => (Own.clone(), q! { #ident }),
        };

        // The declaration of the object. It starts as a copy of the annotated struct and is
        // changed below. If the user has declared the object elsewhere, it is not part of the
        // output.
        let mut item = input.clone();
        let generated = side == Side::Subject && args.object.is_none();
        let (Object, borrow) = match side {
            Side::Object => (Own, None),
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
                    .format(ident)?;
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
                        args.general.attrs.apply(&mut item.attrs);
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
            // string can contain a type. It does no harm that some of the words are no
            // identifiers.
            let taken = q! { #input #Subject #Object }.to_string();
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
                    View: unused_ident(&format!("__{}OptionizeView", ident.unraw())),
                    binder: unused_lifetime("v"),
                    this: unused_lifetime("s"),
                },
            )
        };

        let Data::Struct(data) = &mut item.data else {
            return Err(Error::new(
                span,
                "`optionized` can only be applied to structs",
            ));
        };
        let (partial, upgradable, marked) = match args.partial {
            Some(partial) => {
                let partial = partial.into_inner().unwrap_or_default();
                (true, partial.upgradable.is_present(), partial.marked)
            }
            None => (false, true, None),
        };
        let fields = {
            let context = Context {
                krate,
                ownership: &ownership,
                partial,
                upgradable,
                has_default: args.default.is_some(),
                side,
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
        let marker = marked.and_then(|marked| {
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
                attrs.apply(&mut all);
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
            declarations: {
                let derive = q! { #[derive(#krate::__private::Helper)] };
                match side {
                    Side::Object => q! { #derive #item },
                    Side::Subject if generated => q! { #derive #input #item },
                    Side::Subject => q! { #derive #input },
                }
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
                    index: 0,
                    span: default.span(),
                };
                default.map(|default| traits.default(&Subject, default))
            }),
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
                let mut view = base.clone();
                let lifetime = &hidden.binder;
                view.params.insert(0, pq! { #lifetime });
                view.make_where_clause()
                    .predicates
                    .extend::<[WherePredicate; 2]>([
                        pq! { #Subject: #lifetime },
                        pq! { #Object: #lifetime },
                    ]);
                Params { base, source, view }
            },
            types: Types {
                Source: ownership.apply_to_type(&Object),
                Subject,
                constructor,
                Object,
            },
            ownership,
            fields,
            hidden,
            marker,
            upgradable,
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
