mod args;
mod attrs;
mod codegen;
mod field;
mod utils;

use darling::ast::NestedMeta;
use darling::util::Override;
use darling::{Error, FromAttributes, FromMeta, Result};
use proc_macro2::{Ident, Span, TokenStream};
use quote::{format_ident, quote};
use std::collections::HashSet;
use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::token::{Brace, Paren};
use syn::{
    Data, DeriveInput, Fields, FieldsNamed, FieldsUnnamed, Index, Lifetime, PathArguments,
    parse_quote, parse2,
};

use args::{Borrowed, Crate, FieldArgs, OptionizedArgs, StructArgs};
use codegen::{
    Access, Apply, FieldDefault, Finish, Merge, Optionize, Patch, Retain, Stage, StagedTy,
    StructDefault, Upgrade, Validate, View,
};
use field::{DefaultRule, FieldIr, FieldStrategy, UpgradeConversion};
use utils::{
    collect_idents, extend_where_clause, format, is_deprecated, is_optionize, new_ident, pqs, qs,
    span,
};

fn parse(krate: Crate, input: TokenStream) -> Result<TokenStream> {
    let mut object = parse2::<DeriveInput>(input)?;
    let span = object.span();
    span!(span);

    let args = match StructArgs::from_attributes(&object.attrs) {
        Ok(args) => args,
        Err(error) => {
            // Field attributes parse without the struct's options, so their
            // errors are reported in the same pass.
            let mut errors = vec![error];
            if let Data::Struct(data) = &object.data {
                errors.extend(
                    data.fields
                        .iter()
                        .filter_map(|field| FieldArgs::from_attributes(&field.attrs).err()),
                );
            }
            return Err(Error::multiple(errors));
        }
    };
    let reverse = args.subject.is_some();
    let generated = !reverse && args.object.is_none();
    // Generated code accesses every field, but `forbid(deprecated)` rejects any
    // `allow(deprecated)`. Allow deprecated items only when the mapping can use
    // them; the fields of an external side cannot be inspected.
    let deprecated = |object: &DeriveInput| {
        object.attrs.iter().any(is_deprecated)
            || match &object.data {
                Data::Struct(data) => data
                    .fields
                    .iter()
                    .flat_map(|field| &field.attrs)
                    .any(is_deprecated),
                _ => false,
            }
    };
    let allow = !generated || deprecated(&object);
    let mut declarations = if reverse {
        TokenStream::new()
    } else {
        q! { #[derive(#krate::__private::Optionize)] #object }
    };

    let (partial, upgradable, marked) = match args.partial {
        Some(partial) => {
            let partial = partial.into_inner().unwrap_or_default();
            (
                true,
                partial
                    .upgradable
                    .is_present()
                    .then(|| partial.upgradable.span()),
                partial.marked,
            )
        }
        None => (false, Some(span), None),
    };

    let ident = object.ident.clone();
    #[allow(non_snake_case)]
    let (Subject, subject_constructor) = if let Some(subject) = args.subject {
        let mut path = subject.format(&ident)?;
        // Upgrading builds the subject with a struct literal, which cannot name a
        // qualified path on stable Rust (E0658), while a type alias can.
        if path.qself.is_some() {
            let segment = path.path.segments.last().map(|segment| &segment.ident);
            return Err(Error::custom(
                "`subject` cannot be a qualified path; name the struct or a type alias for it",
            )
            .with_span(&segment.map_or_else(|| path.span(), Ident::span)));
        }
        let ty = q! { #path };
        for segment in &mut path.path.segments {
            if let PathArguments::AngleBracketed(arguments) = &mut segment.arguments {
                arguments.colon2_token.get_or_insert_with(Default::default);
            }
        }
        (ty, q! { #path })
    } else {
        let (_, type_generics, _) = object.generics.split_for_impl();
        (q! { #ident #type_generics }, q! { #ident })
    };

    // The `&` and lifetime of a borrowed object, whose conversions take `&Object`.
    let mut borrow = None;
    #[allow(non_snake_case)]
    let Object = if reverse {
        let (_, type_generics, _) = object.generics.split_for_impl();
        q! { #ident #type_generics }
    } else if let Some(object) = args.object {
        let Borrowed {
            borrow: written,
            inner,
        } = object.format(&ident)?;
        borrow = written;
        q! { #inner }
    } else {
        args.general.attrs.patch(&mut object.attrs);
        let name = match &args.general.name {
            Some(name) => format::<Borrowed<Ident>>(name, &ident)?,
            None => format(&pqs! { ident.span() => "{}Optional"}, &ident)?,
        };
        borrow = name.borrow;
        object.ident = name.inner;
        let name = &object.ident;
        let (_, type_generics, _) = object.generics.split_for_impl();
        q! { #name #type_generics }
    };

    let (originals, marker) = {
        let data = match &mut object.data {
            Data::Struct(data) => data,
            _ => {
                return Err(
                    Error::custom("Optionize can only be derived for structs").with_span(&span)
                );
            }
        };

        let originals = {
            let fields = match &mut data.fields {
                Fields::Named(fields) => &mut fields.named,
                Fields::Unnamed(fields) => &mut fields.unnamed,
                Fields::Unit => &mut Default::default(),
            };
            FieldIr::extract(
                fields,
                krate.clone(),
                partial,
                upgradable.is_some(),
                args.default.is_some(),
                reverse,
            )?
        };

        let marker = if let Some(marked) = marked {
            let span = marked.span();
            let marked = marked.into_inner().unwrap_or_default();

            let mut attrs = vec![pqs! { span => #[doc(hidden)] }];
            marked.attrs.patch(&mut attrs);

            let ident = match (&data.fields, marked.name) {
                (Fields::Named(fields), None) => {
                    let names = fields
                        .named
                        .iter()
                        .filter_map(|f| f.ident.as_ref())
                        .map(|i| i.unraw().to_string())
                        .collect::<HashSet<_>>();
                    let mut ident = "_marker".to_owned();
                    while names.contains(&ident) {
                        ident.insert(0, '_');
                    }
                    Some(format_ident!("{}", ident, span = span))
                }
                (Fields::Unnamed(_), Some(name)) => {
                    return Err(Error::custom(
                        "`name` attribute cannot be used on unnamed structs",
                    )
                    .with_span(&name));
                }
                (_, name) => name,
            };

            let (marker, field) = if let Some(ident) = ident {
                (
                    qs! { ident.span() => #ident: ::core::marker::PhantomData, },
                    pqs! { span =>
                        #(#attrs)*
                        pub #ident: ::core::marker::PhantomData<fn() -> *const #Subject>
                    },
                )
            } else {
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
        } else {
            None
        };

        (originals, marker)
    };

    if reverse {
        declarations.extend(q! { #[derive(#krate::__private::Optionize)] #object });
    } else if generated {
        declarations.extend(q! { #object });
    }
    // `attrs` may deprecate the generated object or its fields.
    let allow = allow || deprecated(&object);

    let generics = object.generics;
    let (impl_generics, _, where_clause) = generics.split_for_impl();
    let where_clause = {
        let mut where_clause = where_clause.cloned().unwrap_or_else(|| pq! { where });
        extend_where_clause(
            &mut where_clause,
            originals
                .iter()
                .filter_map(|field| {
                    let FieldIr {
                        ty, strategy, span, ..
                    } = field;
                    let FieldStrategy::Optionize { nest, convert, .. } = strategy else {
                        return None;
                    };
                    if let Some(convert) = convert {
                        let object = &convert.ty;
                        // `optionize` converts the field into its object type, while
                        // `patch` and `upgrade` convert it back. A direction without a
                        // `with` function converts with `From`; a fallible one uses
                        // `TryFrom`, whose bounds only the operations that convert
                        // back require.
                        return Some([
                            convert
                                .downgrade
                                .is_none()
                                .then(|| pqs! { *span => #object: ::core::convert::From<#ty> }),
                            matches!(convert.upgrade, UpgradeConversion::Infallible(None))
                                .then(|| pqs! { *span => #ty: ::core::convert::From<#object> }),
                            None,
                        ]);
                    }
                    let nest = nest.as_ref()?;
                    Some([
                        Some(pqs! { *span => #nest: #krate::Schema<#ty> }),
                        Some(pqs! { *span => #nest: #krate::Optionize<#ty> }),
                        Some(pqs! { *span => #nest: #krate::Merge<#ty> }),
                    ])
                })
                .flatten()
                .flatten(),
        );
        where_clause
    };
    // The bounds of a bare `try_from`/`try_into`, for the operations that convert
    // into the subject.
    let try_from = originals
        .iter()
        .filter_map(|field| {
            let (convert, Override::Inherit) = field.try_convert()? else {
                return None;
            };
            let (ty, object, span) = (&field.ty, &convert.ty, field.span);
            Some([
                pqs! { span => #ty: ::core::convert::TryFrom<#object> },
                pqs! { span => <#ty as ::core::convert::TryFrom<#object>>::Error: ::core::error::Error + ::core::marker::Send + ::core::marker::Sync + 'static },
            ])
        })
        .flatten()
        .collect::<Vec<_>>();
    // Borrowed objects clone what their conversions cannot take from a borrow.
    let clones = originals
        .iter()
        .filter_map(|field| {
            let ty = field.cloned()?;
            Some(pqs! { field.span => #ty: ::core::clone::Clone })
        })
        .filter(|_| borrow.is_some())
        .collect::<Vec<_>>();
    // Conversion failures and patch failures name the mapping like the
    // validation failures do.
    let info = {
        let subject = Subject.to_string();
        let object = Object.to_string();
        qs! { span => #krate::TypeInfo { subject: #subject, object: #object } }
    };
    let errors = format_ident!("errors", span = Span::mixed_site());
    let mut output = TokenStream::new();
    let this = format_ident!("self", span = Span::mixed_site());

    // Names for the hidden helper types and lifetimes, avoiding every identifier
    // the user wrote.
    let (view, staged, view_lifetime, self_lifetime, borrow) = {
        let mut idents = HashSet::new();
        let fields = originals.iter().map(|field| {
            let ty = &field.ty;
            let (nest, convert) = match &field.strategy {
                FieldStrategy::Optionize { nest, convert, .. } => {
                    (nest.as_ref(), convert.as_ref().map(|convert| &convert.ty))
                }
                FieldStrategy::Skip => (None, None),
            };
            q! { #ty #nest #convert }
        });
        collect_idents(
            q! { #Subject #Object #impl_generics #where_clause #(#fields)* },
            &mut idents,
        );
        let new_lifetime = |lifetime| {
            let ident = new_ident(lifetime, &idents);
            Lifetime::new(&format!("'{ident}"), ident.span())
        };
        let view = format::<Ident>(&pq! { "__{}OptionizeView" }, &ident)?;
        let staged = format::<Ident>(&pq! { "__{}OptionizeStaged" }, &ident)?;
        // A lifetime that is a parameter of the struct is already in scope, which
        // lets the subject borrow from the object. Any other one is a parameter
        // of the borrowed implementations; so is the fresh one for a bare `&`.
        let borrow = borrow.map(|(_, written)| match written {
            Some(lifetime) => {
                let declared = generics.lifetimes().any(|param| param.lifetime == lifetime);
                (lifetime, !declared)
            }
            None => (new_lifetime("o"), true),
        });
        (
            new_ident(&view.to_string(), &idents),
            new_ident(&staged.to_string(), &idents),
            new_lifetime("v"),
            new_lifetime("s"),
            borrow,
        )
    };
    // `TryPatch`, `Patch`, and `Upgrade` are implemented for the target: the
    // object, or a reference to it when borrowed.
    let borrow_lifetime = borrow.as_ref().map(|(lifetime, _)| lifetime);
    #[allow(non_snake_case)]
    let Target = match borrow_lifetime {
        Some(lifetime) => q! { &#lifetime #Object },
        None => q! { #Object },
    };
    let target_generics = {
        let mut generics = generics.clone();
        if let Some((lifetime, true)) = &borrow {
            generics.params.insert(0, parse_quote! { #lifetime });
        }
        generics
    };
    let (target_impl_generics, target_type_generics, _) = target_generics.split_for_impl();
    let access = Access {
        object: &Object,
        borrow: borrow_lifetime,
    };

    {
        let generics = {
            let mut generics = generics.clone();
            generics.params.insert(0, parse_quote! { #view_lifetime });
            let mut where_clause = where_clause.clone();
            where_clause
                .predicates
                .push(pq! { #Subject: #view_lifetime });
            where_clause
                .predicates
                .push(pq! { #Object: #view_lifetime });
            generics.where_clause = Some(where_clause);
            generics
        };
        let (_, type_generics, _) = generics.split_for_impl();

        {
            let (impl_generics, _, where_clause) = generics.split_for_impl();
            let fields = originals.iter().map(|field| {
                let FieldIr {
                    ty,
                    visibility,
                    strategy,
                    local,
                    span,
                    ..
                } = field;
                let ty = if let FieldStrategy::Optionize {
                    nest: Some(nest), ..
                } = strategy
                {
                    qs! { *span => <#nest as #krate::Schema<#ty>>::View<#view_lifetime> }
                } else {
                    qs! { *span => &#view_lifetime #ty }
                };
                qs! { *span => #visibility #local: Option<#ty>, }
            });
            output.extend(q! {
                // A nominal view keeps private field types out of public associated types.
                // The anonymous const keeps the helper out of the surrounding namespace.
                #[doc(hidden)]
                #[allow(private_bounds)]
                pub struct #view #impl_generics #where_clause {
                    #(#fields)*
                    #[allow(clippy::type_complexity)]
                    __marker: ::core::marker::PhantomData<fn() -> &#view_lifetime (#Subject, #Object)>,
                }
            });

            let fields = originals.iter().map(|field| {
                let local = &field.local;
                q! { #local: Option::None, }
            });
            output.extend(q! {
                impl #impl_generics ::core::default::Default for #view #type_generics #where_clause {
                    fn default() -> Self {
                        Self { #(#fields)* __marker: ::core::marker::PhantomData }
                    }
                }
            });
        }

        {
            let fields = originals.iter().map(|field| View {
                field,
                subject: false,
            });
            output.extend(q! {
                #[automatically_derived]
                impl #impl_generics #krate::Schema<#Subject> for #Object #where_clause {
                    type View<#view_lifetime> = #view #type_generics
                    where #Subject: #view_lifetime, Self: #view_lifetime;
                    #[inline]
                    fn view<#self_lifetime>(&#self_lifetime #this) -> <Self as #krate::Schema<#Subject>>::View<#self_lifetime>
                    where #Subject: #self_lifetime, Self: #self_lifetime {
                        #view { #(#fields)* __marker: ::core::marker::PhantomData }
                    }
                }
            });
        }

        {
            let where_clause = {
                let mut where_clause = where_clause.clone();
                extend_where_clause(
                    &mut where_clause,
                    originals
                        .iter()
                        .filter_map(|field| {
                            let FieldIr { ty, strategy, index, span, .. } = field;
                            match strategy {
                                FieldStrategy::Skip => None,
                                // Converted fields have no comparable view entry.
                                FieldStrategy::Optionize { convert: Some(_), .. } => None,
                                FieldStrategy::Optionize { nest: None, .. } => {
                                    Some(pqs! { *span => for<#view_lifetime> &#view_lifetime #ty: #krate::__private::Equal<#index> })
                                }
                                FieldStrategy::Optionize { nest: Some(nest), .. } => {
                                    // The unused binder defers concrete comparison bounds until
                                    // Retain is used, keeping other operations available without it.
                                    Some(pqs! { *span => for<#view_lifetime> #nest: #krate::Retain<#ty> })
                                }
                            }
                        }),
                );
                where_clause
            };
            let baseline = format_ident!("baseline", span = Span::mixed_site());
            let remains = format_ident!("remains", span = Span::mixed_site());
            let fields = originals.iter().map(|field| Retain {
                field,
                baseline: &baseline,
                remains: &remains,
            });
            output.extend(q! {
                #[automatically_derived]
                impl #impl_generics #krate::Retain<#Subject, #Object> for #Object #where_clause {
                    #[inline]
                    fn retain_view<#view_lifetime>(&mut #this, #baseline: #view #type_generics) -> bool
                    where #Subject: #view_lifetime, #Object: #view_lifetime {
                        let mut #remains = false;
                        #(#fields)*
                        #remains
                    }
                }
            });
        }

        {
            // Only complete baselines need nested subject views. Defer these bounds so
            // concrete nested objects remain usable without subject implementations.
            let where_clause = {
                let mut where_clause = where_clause.clone();
                extend_where_clause(
                    &mut where_clause,
                    originals.iter().filter_map(|field| {
                        let FieldIr {
                            ty, strategy, span, ..
                        } = field;
                        let FieldStrategy::Optionize {
                            nest: Some(nest), ..
                        } = strategy
                        else {
                            return None;
                        };
                        Some(pqs! { *span => for<#view_lifetime> #ty: #krate::Schema<#ty, #nest> })
                    }),
                );
                where_clause
            };
            let fields = originals.iter().map(|field| View {
                field,
                subject: true,
            });
            output.extend(q! {
                #[automatically_derived]
                impl #impl_generics #krate::Schema<#Subject, #Object> for #Subject #where_clause {
                    type View<#view_lifetime> = #view #type_generics
                    where #Subject: #view_lifetime, #Object: #view_lifetime;
                    #[inline]
                    fn view<#self_lifetime>(&#self_lifetime #this) -> <#Object as #krate::Schema<#Subject>>::View<#self_lifetime>
                    where #Subject: #self_lifetime, #Object: #self_lifetime {
                        #view { #(#fields)* __marker: ::core::marker::PhantomData }
                    }
                }
            });
        }
    }

    output.extend(q! {
        #[automatically_derived]
        impl #impl_generics #krate::Load<#Object> for #Subject #where_clause {}
        #[automatically_derived]
        impl #impl_generics #krate::Downgrade<#Object> for #Subject #where_clause {}
    });
    if borrow.is_some() {
        output.extend(q! {
            #[automatically_derived]
            impl #target_impl_generics #krate::Load<#Target> for #Subject #where_clause {}
        });
    }

    {
        let subject = format_ident!("subject", span = Span::mixed_site());

        let optionize = {
            let fields = originals.iter().map(|field| Optionize {
                field,
                subject: &subject,
            });
            q! {
                #[inline]
                fn optionize(#subject: #Subject) -> Self {
                    #[allow(clippy::init_numbered_fields)]
                    Self { #(#fields)* #marker }
                }
            }
        };
        let merge = {
            let other = format_ident!("other", span = Span::mixed_site());
            let fields = originals.iter().map(|field| Merge {
                field,
                other: &other,
            });
            q! {
                #[inline]
                fn merge(&mut #this, #other: Self) { #(#fields)* }
            }
        };

        output.extend(q! {
            #[automatically_derived]
            impl #impl_generics #krate::Optionize<#Subject> for #Object #where_clause {
                #optionize
            }
            #[automatically_derived]
            impl #impl_generics #krate::Merge<#Subject> for #Object #where_clause {
                #merge
            }
        });

        // Every nested object stages through `TryPatch`, since this macro cannot see
        // whether a child can fail; the trait system decides that for `Patch` below.
        let where_clause_try_patch = {
            let mut where_clause = where_clause.clone();
            extend_where_clause(
                &mut where_clause,
                originals
                    .iter()
                    .filter_map(|field| {
                        let FieldIr {
                            ty, strategy, span, ..
                        } = field;
                        let FieldStrategy::Optionize {
                            nest: Some(nest), ..
                        } = strategy
                        else {
                            return None;
                        };
                        let nest = access.reference(nest);
                        Some([
                            pqs! { *span => #nest: #krate::TryPatch<#ty> },
                            // Only the yielded errors are boxed; their collection may borrow.
                            pqs! { *span => <<#nest as #krate::TryPatch<#ty>>::PatchErrors as ::core::iter::IntoIterator>::Item: 'static },
                        ])
                    })
                    .flatten(),
            );
            extend_where_clause(&mut where_clause, try_from.iter().cloned());
            extend_where_clause(&mut where_clause, clones.iter().cloned());
            where_clause
        };
        if !originals.iter().any(FieldIr::can_fail) {
            // Nothing can fail, so staging is the object itself.
            let where_clause = &where_clause_try_patch;
            output.extend(q! {
                #[automatically_derived]
                impl #target_impl_generics #krate::TryPatch<#Subject> for #Target #where_clause {
                    type Staged = Self;
                    type PatchErrors = #krate::ErrorCollection;
                    #[inline]
                    fn stage(#this) -> ::core::result::Result<Self, #krate::ErrorCollection> {
                        ::core::result::Result::Ok(#this)
                    }
                    #[inline]
                    fn apply(staged: Self, #subject: &mut #Subject) {
                        <Self as #krate::Patch<#Subject>>::patch(staged, #subject)
                    }
                }
            });
        } else {
            // `stage` runs everything that can fail and keeps the results, then
            // `apply` only writes them, so a failure anywhere in the tree leaves the
            // subject untouched.
            let where_clause = &where_clause_try_patch;
            let fields = originals.iter().map(|field| StagedTy { field, access });
            let stages = originals.iter().map(|field| Stage {
                field,
                info: &info,
                errors: &errors,
                access,
            });
            let finish = originals.iter().map(Finish);
            let locals = originals
                .iter()
                .filter(|field| matches!(field.strategy, FieldStrategy::Optionize { .. }))
                .map(|field| &field.local)
                .collect::<Vec<_>>();
            let applies = originals.iter().map(|field| Apply {
                field,
                subject: &subject,
                access,
            });
            output.extend(q! {
                // A nominal type keeps private field types out of the public `Staged`.
                #[doc(hidden)]
                #[allow(private_bounds)]
                pub struct #staged #target_impl_generics #where_clause {
                    #(#fields)*
                    #[allow(clippy::type_complexity)]
                    __marker: ::core::marker::PhantomData<fn() -> (#Subject, #Target)>,
                }
                #[automatically_derived]
                impl #target_impl_generics #krate::TryPatch<#Subject> for #Target #where_clause {
                    type Staged = #staged #target_type_generics;
                    type PatchErrors = #krate::ErrorCollection;
                    #[inline]
                    fn stage(#this) -> ::core::result::Result<Self::Staged, Self::PatchErrors> {
                        let mut #errors = #krate::ErrorCollection::default();
                        #(#stages)*
                        if !#errors.is_empty() {
                            return ::core::result::Result::Err(#errors);
                        }
                        #(#finish)*
                        ::core::result::Result::Ok(#staged {
                            #(#locals: #locals,)*
                            __marker: ::core::marker::PhantomData,
                        })
                    }
                    #[inline]
                    fn apply(staged: Self::Staged, #subject: &mut #Subject) {
                        let #staged { #(#locals,)* .. } = staged;
                        #(#applies)*
                    }
                }
            });
        }

        // A fallible conversion of its own rules `Patch` out. Otherwise the object
        // patches infallibly exactly when every nested object does; the unused binder
        // defers those bounds until `Patch` is used, so a fallible child disables this
        // implementation instead of failing to compile.
        if !originals.iter().any(|field| field.try_convert().is_some()) {
            let where_clause = {
                let mut where_clause = where_clause.clone();
                extend_where_clause(
                    &mut where_clause,
                    originals.iter().filter_map(|field| {
                        let FieldIr {
                            ty, strategy, span, ..
                        } = field;
                        let FieldStrategy::Optionize {
                            nest: Some(nest), ..
                        } = strategy
                        else {
                            return None;
                        };
                        let nest = access.reference(nest);
                        Some(pqs! { *span => for<#view_lifetime> #nest: #krate::Patch<#ty> })
                    }),
                );
                extend_where_clause(&mut where_clause, clones.iter().cloned());
                where_clause
            };
            let fields = originals.iter().map(|field| Patch {
                field,
                subject: &subject,
                access,
            });
            output.extend(q! {
                #[automatically_derived]
                impl #target_impl_generics #krate::Patch<#Subject> for #Target #where_clause {
                    #[inline]
                    fn patch(#this, #subject: &mut #Subject) { #(#fields)* }
                }
            });
        }
    }

    if let Some(span) = upgradable {
        let where_clause = {
            let mut where_clause = where_clause;
            extend_where_clause(
                &mut where_clause,
                originals
                    .iter()
                    .filter_map(|field| {
                        let FieldIr {
                            ty, strategy, span, ..
                        } = field;
                        let FieldStrategy::Optionize {
                            nest: Some(nest), ..
                        } = strategy
                        else {
                            return None;
                        };
                        let nest = access.reference(nest);
                        Some([
                            pqs! { *span => #nest: #krate::Upgrade<#ty> },
                            // Only the yielded errors are boxed; their collection may borrow.
                            pqs! { *span => <<#nest as #krate::Upgrade<#ty>>::UpgradeErrors as ::core::iter::IntoIterator>::Item: 'static },
                        ])
                    })
                    .flatten(),
            );
            extend_where_clause(&mut where_clause, try_from.iter().cloned());
            extend_where_clause(&mut where_clause, clones.iter().cloned());
            extend_where_clause(
                &mut where_clause,
                originals.iter().filter_map(|field| {
                    let FieldIr {
                        ty, default, span, ..
                    } = field;
                    matches!(default, Some(DefaultRule::Field(Override::Inherit))).then(|| {
                        pqs! { *span => #ty: ::core::default::Default }
                    })
                }),
            );
            if let Some(default) = &args.default
                && matches!(**default, Override::Inherit)
            {
                where_clause
                    .predicates
                    .push(pqs! { default.span() => #Subject: ::core::default::Default });
            }
            where_clause
        };
        let failed = format_ident!("failed", span = Span::mixed_site());
        let validate = {
            let fields = originals.iter().map(|field| Validate {
                field,
                info: &info,
                failed: &failed,
                errors: &errors,
                access,
            });
            qs! { span =>
                #[inline]
                fn validate(&#this) -> ::core::result::Result<(), Self::UpgradeErrors> {
                    let mut #failed = false;
                    let mut #errors = #krate::ErrorCollection::default();
                    #(#fields)*
                    if !#failed {
                        ::core::result::Result::Ok(())
                    } else {
                        ::core::result::Result::Err(#errors)
                    }
                }
            }
        };
        let upgrade = {
            let default = args.default.as_ref().map(|default| StructDefault {
                span: default.span(),
                default,
                subject: &Subject,
                constructor: &subject_constructor,
                fields: &originals,
                access,
            });
            let defaults = originals.iter().map(|field| FieldDefault { field, access });
            let upgrades = originals.iter().map(|field| Upgrade {
                field,
                info: &info,
                errors: &errors,
                access,
            });
            let finish = originals.iter().map(Finish);
            let fields = originals.iter().map(|field| {
                let FieldIr {
                    original,
                    local,
                    span,
                    ..
                } = field;
                qs! { *span => #original: #local, }
            });
            qs! { span =>
                #[inline]
                fn upgrade(#this) -> ::core::result::Result<#Subject, Self::UpgradeErrors> {
                    <Self as #krate::Upgrade<#Subject>>::validate(&#this)?;
                    #default
                    #(#defaults)*
                    // Every field is upgraded before returning, to report all failures.
                    #[allow(unused_mut)]
                    let mut #errors = #krate::ErrorCollection::default();
                    #(#upgrades)*
                    if !#errors.is_empty() {
                        return ::core::result::Result::Err(#errors);
                    }
                    #(#finish)*
                    #[allow(clippy::init_numbered_fields)]
                    ::core::result::Result::Ok(#subject_constructor { #(#fields)* })
                }
            }
        };

        output.extend(qs! { span =>
            #[automatically_derived]
            impl #target_impl_generics #krate::Upgrade<#Subject> for #Target #where_clause {
                type UpgradeErrors = #krate::ErrorCollection;
                #validate
                #upgrade
            }
        });
    }

    let allow = allow.then(|| q! { #[allow(deprecated)] });
    Ok(q! {
        #declarations
        #allow
        const _: () = { #output };
    })
}

pub fn proc(args: TokenStream, input: &TokenStream) -> Result<TokenStream> {
    let args = OptionizedArgs::from_list(&NestedMeta::parse_meta_list(args)?)?;
    let krate = args.krate.unwrap_or_else(Crate::infer);
    Ok(quote! {
        #[derive(#krate::__private::Prepare)]
        #[#krate::__private::discard]
        #[#krate::__private::expand(crate = #krate)]
        #input
    })
}

/// Remove every `#[optionize(...)]` attribute from the struct and its fields,
/// so rejected macro arguments are the only error reported.
pub fn strip(input: &TokenStream) -> TokenStream {
    let Ok(mut input) = parse2::<DeriveInput>(input.clone()) else {
        return input.clone();
    };
    input.attrs.retain(|attr| !is_optionize(attr));
    if let Data::Struct(data) = &mut input.data {
        for field in data.fields.iter_mut() {
            field.attrs.retain(|attr| !is_optionize(attr));
        }
    }
    quote! { #input }
}

pub fn expand(args: TokenStream, input: &TokenStream) -> Result<TokenStream> {
    let args = OptionizedArgs::from_list(&NestedMeta::parse_meta_list(args)?)?;
    let krate = args.krate.unwrap_or_else(Crate::infer);
    Ok(parse(krate.clone(), input.clone()).unwrap_or_else(|error| {
        let error = error.write_errors();
        quote! {
            #[derive(#krate::__private::Optionize)]
            #input
            #error
        }
    }))
}

#[cfg(test)]
mod tests;
