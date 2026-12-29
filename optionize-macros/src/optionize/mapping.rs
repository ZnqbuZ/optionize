//! The parsed mapping between the subject and its object, which every impl is
//! emitted from.

use darling::util::Override;
use darling::{Error, FromAttributes, Result};
use proc_macro2::{Ident, Span, TokenStream, TokenTree};
use quote::format_ident;
use std::collections::HashSet;
use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::token::{Brace, Paren};
use syn::{
    Data, DataStruct, DeriveInput, Fields, FieldsNamed, FieldsUnnamed, Generics, Index, Lifetime,
    Member, PathArguments, Type, TypePath, WhereClause, WherePredicate, parse_quote, parse2,
};

use super::args::{Borrowed, FieldArgs, FunctionArg, Keyed, MarkedArgs, StructArgs};
use super::common::{Crate, pqs, qs};
use super::field::{Direction, FieldIr, Options};
use super::utils::{format, is_deprecated, span};

/// Everything the impls are emitted from, built once by [`Mapping::new`].
pub(super) struct Mapping {
    pub(super) krate: Crate,
    /// The span of the whole struct, which the generated tokens borrow.
    pub(super) span: Span,
    pub(super) types: Types,
    pub(super) params: Params,
    pub(super) receiver: Receiver,
    pub(super) fields: Vec<FieldIr>,
    pub(super) bounds: Bounds,
    pub(super) hidden: Hidden,
    /// How the object's struct literal fills the field that records the
    /// subject, written by `partial(marked)`.
    pub(super) marker: Option<TokenStream>,
    /// The span of `upgradable`, when upgrading is implemented.
    pub(super) upgradable: Option<Span>,
    /// The struct's `default`.
    pub(super) default: Option<Keyed<Override<FunctionArg>>>,
    /// The `TypeInfo` naming the mapping in the errors.
    pub(super) info: TokenStream,
    /// The struct(s) the macro leaves behind, before the impls.
    declarations: TokenStream,
    /// Whether the impls need `allow(deprecated)`.
    allow: bool,
}

pub(super) struct Types {
    pub(super) subject: TokenStream,
    /// The path the subject's struct literal is written with.
    pub(super) constructor: TokenStream,
    pub(super) object: TokenStream,
    /// What `TryPatch`, `Patch`, and `Upgrade` are implemented for: the object,
    /// or a reference to it when borrowed.
    pub(super) target: TokenStream,
}

/// The generics the impls and the hidden types declare.
pub(super) struct Params {
    /// The struct's own.
    pub(super) base: Generics,
    /// Those of the target: the struct's, and the borrow's lifetime when the
    /// struct does not declare it.
    pub(super) target: Generics,
    /// Those of the hidden view: the struct's after its lifetime, with the
    /// common bounds.
    pub(super) view: Generics,
}

/// How the operations into the subject receive the object.
pub(super) enum Receiver {
    Owned,
    /// As `&'lifetime Object`. A lifetime the struct `declared` is in scope,
    /// which lets the subject borrow from the object.
    Borrowed {
        lifetime: Lifetime,
        declared: bool,
    },
}

pub(super) struct Bounds {
    /// What every impl requires, from the struct and from its fields.
    pub(super) common: WhereClause,
    /// The bounds of a bare `try_from`/`try_into`, for the operations into
    /// the subject.
    pub(super) fallible: Vec<WherePredicate>,
    /// What a borrowed object clones, since it cannot move it out.
    pub(super) cloned: Vec<WherePredicate>,
}

/// The names of the hidden types and lifetimes, avoiding every identifier the
/// user wrote.
pub(super) struct Hidden {
    pub(super) view: Ident,
    pub(super) staged: Ident,
    pub(super) lifetimes: Lifetimes,
}

pub(super) struct Lifetimes {
    /// The view's, also the binder that defers bounds.
    pub(super) view: Lifetime,
    /// The one of `&self` in `Schema::view`.
    pub(super) this: Lifetime,
}

impl Mapping {
    pub(super) fn new(krate: Crate, input: TokenStream) -> Result<Self> {
        let mut item = parse2::<DeriveInput>(input)?;
        let span = item.span();
        span!(span);

        let args = arguments(&item)?;
        let direction = match args.subject {
            Some(_) => Direction::Reverse,
            None => Direction::Forward,
        };
        let generated = direction == Direction::Forward && args.object.is_none();
        // Generated code accesses every field, but `forbid(deprecated)` rejects any
        // `allow(deprecated)`. Allow deprecated items only when the mapping can use
        // them; the fields of an external side cannot be inspected.
        let mut allow = !generated || deprecates(&item);
        let mut declarations = match direction {
            Direction::Forward => q! { #[derive(#krate::__private::Helper)] #item },
            Direction::Reverse => TokenStream::new(),
        };

        let (partial, upgradable, marked) = match args.partial {
            Some(partial) => {
                let partial = partial.into_inner().unwrap_or_default();
                let upgradable = &partial.upgradable;
                let upgradable = upgradable.is_present().then(|| upgradable.span());
                (true, upgradable, partial.marked)
            }
            None => (false, Some(span), None),
        };

        let ident = item.ident.clone();
        let own = {
            let (_, type_generics, _) = item.generics.split_for_impl();
            q! { #ident #type_generics }
        };
        let (subject, constructor) = match args.subject {
            Some(subject) => paths(subject.format(&ident)?)?,
            None => (own.clone(), q! { #ident }),
        };
        // The lifetime written after the `&` of a borrowed object, if any.
        let (object, borrow) = match (direction, args.object) {
            (Direction::Reverse, _) => (own, None),
            (Direction::Forward, Some(object)) => {
                let Borrowed { borrow, inner } = object.format(&ident)?;
                (q! { #inner }, borrow)
            }
            (Direction::Forward, None) => {
                args.general.attrs.patch(&mut item.attrs);
                let name = match &args.general.name {
                    Some(name) => format::<Borrowed<Ident>>(name, &ident)?,
                    None => format(&pqs! { ident.span() => "{}Optional" }, &ident)?,
                };
                item.ident = name.inner;
                let ident = &item.ident;
                let (_, type_generics, _) = item.generics.split_for_impl();
                (q! { #ident #type_generics }, name.borrow)
            }
        };
        let borrow = borrow.map(|(_, lifetime)| lifetime);

        let Data::Struct(data) = &mut item.data else {
            return Err(Error::custom("Optionize can only be derived for structs").with_span(&span));
        };
        let fields = {
            let fields = match &mut data.fields {
                Fields::Named(fields) => &mut fields.named,
                Fields::Unnamed(fields) => &mut fields.unnamed,
                Fields::Unit => &mut Default::default(),
            };
            let options = Options {
                krate: krate.clone(),
                partial,
                upgradable: upgradable.is_some(),
                defaults: args.default.is_some(),
                direction,
            };
            FieldIr::extract(fields, &options)?
        };
        let marker = marked
            .map(|marked| marker(data, marked, &subject))
            .transpose()?;

        match direction {
            Direction::Reverse => {
                declarations.extend(q! { #[derive(#krate::__private::Helper)] #item });
            }
            Direction::Forward if generated => declarations.extend(q! { #item }),
            Direction::Forward => {}
        }
        // `attrs` may deprecate the generated object or its fields.
        allow |= deprecates(&item);

        let base = item.generics;
        let common = Bounds::common(&base, &fields, &krate);
        let names = {
            let (impl_generics, _, _) = base.split_for_impl();
            let types = fields.iter().map(|field| {
                let ty = &field.ty;
                let other = field.nest().or(field.conversion().map(|it| &it.object));
                q! { #ty #other }
            });
            Names::collect(q! { #subject #object #impl_generics #common #(#types)* })
        };
        let receiver = Receiver::new(borrow, &base, &names);
        let hidden = Hidden::new(&ident, &names);
        let bounds = Bounds::new(common, &fields, &receiver, &krate);
        let types = Types {
            target: match &receiver {
                Receiver::Owned => object.clone(),
                Receiver::Borrowed { lifetime, .. } => q! { &#lifetime #object },
            },
            subject,
            constructor,
            object,
        };
        let params = Params::new(base, &receiver, &hidden.lifetimes.view, &types, &bounds);
        let info = {
            let subject = types.subject.to_string();
            let object = types.object.to_string();
            q! { #krate::TypeInfo { subject: #subject, object: #object } }
        };

        Ok(Self {
            krate,
            span,
            types,
            params,
            receiver,
            fields,
            bounds,
            hidden,
            marker,
            upgradable,
            default: args.default,
            info,
            declarations,
            allow,
        })
    }

    /// The impls inside an anonymous const, which keeps the hidden types out of
    /// the surrounding namespace, after the declarations.
    pub(super) fn wrap(&self, impls: TokenStream) -> TokenStream {
        span!(self.span);
        let declarations = &self.declarations;
        let allow = self.allow.then(|| q! { #[allow(deprecated)] });
        q! {
            #declarations
            #allow
            const _: () = { #impls };
        }
    }
}

impl Params {
    fn new(
        base: Generics,
        receiver: &Receiver,
        lifetime: &Lifetime,
        types: &Types,
        bounds: &Bounds,
    ) -> Self {
        let mut target = base.clone();
        if let Receiver::Borrowed {
            lifetime,
            declared: false,
        } = receiver
        {
            target.params.insert(0, parse_quote! { #lifetime });
        }
        let mut view = base.clone();
        view.params.insert(0, parse_quote! { #lifetime });
        let mut where_clause = bounds.common.clone();
        let Types {
            subject, object, ..
        } = types;
        where_clause
            .predicates
            .push(parse_quote! { #subject: #lifetime });
        where_clause
            .predicates
            .push(parse_quote! { #object: #lifetime });
        view.where_clause = Some(where_clause);
        Self { base, target, view }
    }
}

impl Receiver {
    fn new(borrow: Option<Option<Lifetime>>, generics: &Generics, names: &Names) -> Self {
        match borrow {
            None => Self::Owned,
            Some(Some(lifetime)) => {
                let declared = generics.lifetimes().any(|param| param.lifetime == lifetime);
                Self::Borrowed { lifetime, declared }
            }
            // A bare `&` borrows for a fresh lifetime.
            Some(None) => Self::Borrowed {
                lifetime: names.lifetime("o"),
                declared: false,
            },
        }
    }

    /// `ty`, or `&'o ty` when borrowed: the type through which a nested object
    /// implements the traits, and the parameter of a conversion function.
    pub(super) fn through(&self, ty: &Type) -> TokenStream {
        // Spans of the user's type keep errors on the user's tokens.
        span!(ty.span());
        match self {
            Self::Owned => q! { #ty },
            Self::Borrowed { lifetime, .. } => q! { &#lifetime #ty },
        }
    }

    /// `value`, borrowed once more when the object is.
    pub(super) fn borrow(&self, span: Span, value: TokenStream) -> TokenStream {
        span!(span);
        match self {
            Self::Owned => value,
            Self::Borrowed { .. } => q! { &#value },
        }
    }

    /// A field of the object: moved out of an owned one, borrowed from a
    /// borrowed one.
    pub(super) fn read(&self, span: Span, member: &Member) -> TokenStream {
        span!(span);
        self.borrow(span, q! { self.#member })
    }

    /// A value taken by value, which a borrowed object clones.
    pub(super) fn take(&self, span: Span, value: TokenStream) -> TokenStream {
        span!(span);
        match self {
            Self::Owned => value,
            Self::Borrowed { .. } => q! { ::core::clone::Clone::clone(#value) },
        }
    }

    /// The object as the `&Object` default callbacks take either way.
    pub(super) fn object(&self, span: Span) -> TokenStream {
        span!(span);
        match self {
            Self::Owned => q! { &self },
            Self::Borrowed { .. } => q! { self },
        }
    }
}

impl Bounds {
    /// The struct's bounds, and those its fields put on every impl.
    fn common(generics: &Generics, fields: &[FieldIr], krate: &Crate) -> WhereClause {
        let mut common = generics
            .where_clause
            .clone()
            .unwrap_or_else(|| parse_quote! { where });
        extend(
            &mut common,
            fields.iter().flat_map(|field| field.bounds(krate)),
        );
        common
    }

    fn new(common: WhereClause, fields: &[FieldIr], receiver: &Receiver, krate: &Crate) -> Self {
        let fallible = fields.iter()
            .filter_map(|field| {
                let conversion = field.conversion()?;
                let Override::Inherit = conversion.fallible()? else {
                    return None;
                };
                let (ty, object) = (&field.ty, &conversion.object);
                span!(field.span);
                Some([
                    pq! { #ty: ::core::convert::TryFrom<#object> },
                    // The error is stored as a boxed source; an error type that
                    // is not `core::error::Error` can still convert into it.
                    pq! { <#ty as ::core::convert::TryFrom<#object>>::Error: ::core::convert::Into<#krate::__private::alloc::boxed::Box<dyn ::core::error::Error + ::core::marker::Send + ::core::marker::Sync + 'static>> },
                ])
            })
            .flatten()
            .collect();
        let cloned = match receiver {
            Receiver::Owned => Vec::new(),
            Receiver::Borrowed { .. } => fields
                .iter()
                .filter_map(|field| {
                    let ty = field.cloned()?;
                    Some(pqs! { field.span => #ty: ::core::clone::Clone })
                })
                .collect(),
        };
        Self {
            common,
            fallible,
            cloned,
        }
    }

    /// The common bounds, plus `predicates`.
    pub(super) fn with(&self, predicates: impl IntoIterator<Item = WherePredicate>) -> WhereClause {
        let mut where_clause = self.common.clone();
        extend(&mut where_clause, predicates);
        where_clause
    }
}

/// Adds the `predicates` that `where_clause` lacks.
fn extend(where_clause: &mut WhereClause, predicates: impl IntoIterator<Item = WherePredicate>) {
    let mut seen = where_clause
        .predicates
        .iter()
        .cloned()
        .collect::<HashSet<_>>();
    where_clause.predicates.extend(
        predicates
            .into_iter()
            .filter(|predicate| seen.insert(predicate.clone())),
    );
}

impl Hidden {
    fn new(ident: &Ident, names: &Names) -> Self {
        let ident = ident.unraw();
        Self {
            view: names.ident(&format!("__{ident}OptionizeView")),
            staged: names.ident(&format!("__{ident}OptionizeStaged")),
            lifetimes: Lifetimes {
                view: names.lifetime("v"),
                this: names.lifetime("s"),
            },
        }
    }
}

/// Every identifier the user wrote, which the hidden names avoid.
struct Names(HashSet<String>);

impl Names {
    fn collect(tokens: TokenStream) -> Self {
        fn visit(tokens: TokenStream, names: &mut HashSet<String>) {
            for token in tokens {
                match token {
                    TokenTree::Ident(ident) => {
                        names.insert(ident.unraw().to_string());
                    }
                    TokenTree::Group(group) => visit(group.stream(), names),
                    _ => {}
                }
            }
        }
        let mut names = HashSet::new();
        visit(tokens, &mut names);
        Self(names)
    }

    /// `name`, numbered until no identifier uses it.
    fn ident(&self, name: &str) -> Ident {
        let (mut ident, mut i) = (name.to_owned(), 0);
        while self.0.contains(&ident) {
            ident = format!("{name}{i:X}");
            i += 1;
        }
        format_ident!("{ident}", span = Span::mixed_site())
    }

    fn lifetime(&self, name: &str) -> Lifetime {
        let ident = self.ident(name);
        Lifetime::new(&format!("'{ident}"), ident.span())
    }
}

fn arguments(item: &DeriveInput) -> Result<StructArgs> {
    StructArgs::from_attributes(&item.attrs).map_err(|error| {
        // Field attributes parse without the struct's options, so their
        // errors are reported in the same pass.
        let mut errors = vec![error];
        if let Data::Struct(data) = &item.data {
            errors.extend(
                data.fields
                    .iter()
                    .filter_map(|field| FieldArgs::from_attributes(&field.attrs).err()),
            );
        }
        Error::multiple(errors)
    })
}

fn deprecates(item: &DeriveInput) -> bool {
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

/// The subject's type, and the path its struct literal is written with.
fn paths(mut path: TypePath) -> Result<(TokenStream, TokenStream)> {
    // Upgrading builds the subject with a struct literal, which cannot name a
    // qualified path on stable Rust (E0658), while a type alias can.
    if path.qself.is_some() {
        let segment = path.path.segments.last().map(|segment| &segment.ident);
        return Err(Error::custom(
            "`subject` cannot be a qualified path; name the struct or a type alias for it",
        )
        .with_span(&segment.map_or_else(|| path.span(), Ident::span)));
    }
    let ty = quote::quote! { #path };
    for segment in &mut path.path.segments {
        if let PathArguments::AngleBracketed(arguments) = &mut segment.arguments {
            arguments.colon2_token.get_or_insert_with(Default::default);
        }
    }
    Ok((ty, quote::quote! { #path }))
}

/// Adds the field that records the subject to the object, and returns how a
/// struct literal fills it.
fn marker(
    data: &mut DataStruct,
    marked: Keyed<Override<MarkedArgs>>,
    subject: &TokenStream,
) -> Result<TokenStream> {
    let span = marked.span();
    span!(span);
    let marked = marked.into_inner().unwrap_or_default();

    let mut attrs = vec![pq! { #[doc(hidden)] }];
    marked.attrs.patch(&mut attrs);

    let ident = match (&data.fields, marked.name) {
        (Fields::Named(fields), None) => {
            let names = fields
                .named
                .iter()
                .filter_map(|field| field.ident.as_ref())
                .map(|ident| ident.unraw().to_string())
                .collect::<HashSet<_>>();
            let mut ident = "_marker".to_owned();
            while names.contains(&ident) {
                ident.insert(0, '_');
            }
            Some(format_ident!("{}", ident, span = span))
        }
        (Fields::Unnamed(_), Some(name)) => {
            return Err(
                Error::custom("`name` attribute cannot be used on unnamed structs")
                    .with_span(&name),
            );
        }
        (_, name) => name,
    };

    let (marker, field) = match ident {
        Some(ident) => (
            qs! { ident.span() => #ident: ::core::marker::PhantomData, },
            pq! {
                #(#attrs)*
                pub #ident: ::core::marker::PhantomData<fn() -> *const #subject>
            },
        ),
        None => {
            let index = Index {
                index: data.fields.len() as u32,
                span,
            };
            (
                q! { #index: ::core::marker::PhantomData, },
                pq! {
                    #(#attrs)*
                    pub ::core::marker::PhantomData<fn() -> *const #subject>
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
    Ok(marker)
}
