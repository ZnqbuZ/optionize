use darling::FromMeta;
use proc_macro2::Span;
use std::slice;
use syn::parse::{Parse, ParseStream, Parser};
use syn::spanned::Spanned;
use syn::token::{Bracket, Pound};
use syn::{AttrStyle, Attribute, Lit, Meta, Path, Result, Token, parse_quote};

use crate::optionize::common::{is_own, lints};

/// One item in the list of `attrs(...)`.
#[derive(Debug)]
enum AttributeItem {
    /// `..`, which selects all original attributes.
    All,
    /// `+path`, which selects the original attributes with this path.
    Include(Path),
    /// `-path`, which excludes the original attributes with this path.
    Exclude(Path),
    /// An attribute that is added.
    Attribute(Meta),
}

impl Parse for AttributeItem {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        if input.peek(Token![..]) {
            input.parse::<Token![..]>()?;
            Ok(Self::All)
        } else if input.peek(Token![+]) || input.peek(Token![-]) {
            let include = input.parse::<Option<Token![+]>>()?.is_some();
            if !include {
                input.parse::<Token![-]>()?;
            }
            let path = input.call(Path::parse_mod_style)?;
            if !input.is_empty() && !input.peek(Token![,]) {
                return Err(input.error("attribute selectors accept only a path"));
            }
            Ok(if include {
                Self::Include(path)
            } else {
                Self::Exclude(path)
            })
        } else {
            input.parse().map(Self::Attribute)
        }
    }
}

#[derive(Debug)]
struct AttributeList {
    items: Vec<AttributeItem>,
    span: Span,
}

impl FromMeta for AttributeList {
    fn from_meta(meta: &Meta) -> darling::Result<Self> {
        (match meta {
            Meta::List(meta) => {
                let mut errors = darling::Error::accumulator();
                let attributes = (|input: ParseStream<'_>| {
                    let mut attributes = Vec::new();
                    while !input.is_empty() {
                        if input.peek(Lit) {
                            errors.push(
                                darling::Error::unsupported_format("literal")
                                    .with_span(&input.parse::<Lit>()?),
                            );
                        } else {
                            attributes.push(input.parse()?);
                        }
                        if !input.is_empty() {
                            input.parse::<Token![,]>()?;
                        }
                    }
                    Ok(Self {
                        items: attributes,
                        span: meta.span(),
                    })
                })
                .parse2(meta.tokens.clone());
                errors
                    .finish_with(attributes)?
                    .map_err(darling::Error::from)
            }
            Meta::Path(_) => Self::from_word(),
            Meta::NameValue(meta) => Self::from_expr(&meta.value),
        })
        .map_err(|error| error.with_span(meta))
    }
}

/// All lists `attrs(...)` that the user has written for one struct or field. Several lists have
/// the same effect as a single one with all of their items.
#[derive(Debug, Default, FromMeta)]
#[darling(default)]
pub struct AttributeArgs {
    #[darling(rename = "attrs", multiple)]
    lists: Vec<AttributeList>,
}

impl AttributeArgs {
    pub fn span(&self) -> Option<Span> {
        self.lists
            .iter()
            .map(|list| list.span)
            .reduce(|span, other| span.join(other).unwrap_or(other))
    }
}

/// Turns `attrs`, the attributes of the annotated struct or field, into those that it has in the
/// object.
///
/// This applies all `args` one after the other, and each of them selects from the result of the
/// one before. It removes the attributes that its lists do not select, and adds the ones that its
/// lists contain. Without any list, all attributes are kept. `#[optionize(...)]` is always
/// removed.
///
/// `copied` says that the object is a copy of the annotated struct, which stays as it is. A lint
/// that the user expects in the original need not occur in the copy, where a field can have
/// another name or type, and the compiler warns about each `#[expect(...)]` without a lint. So
/// those from the original become `#[allow(...)]` in the copy, as [`lints`] does it for the
/// implementations. An `expect(...)` that the user has written in `attrs(...)` is about the copy
/// and stays as it is.
pub fn inherit<'a>(
    attrs: &mut Vec<Attribute>,
    args: impl IntoIterator<Item = &'a AttributeArgs>,
    copied: bool,
) {
    let mut added = Vec::<Attribute>::new();
    for args in args {
        let mut all = args.lists.is_empty();
        let mut include = Vec::new();
        let mut exclude = Vec::new();
        let mut new = Vec::new();
        for item in args.lists.iter().flat_map(|list| &list.items) {
            match item {
                AttributeItem::All => all = true,
                AttributeItem::Include(path) => include.push(path),
                AttributeItem::Exclude(path) => exclude.push(path),
                AttributeItem::Attribute(meta) => {
                    let span = meta.span();
                    new.push(Attribute {
                        pound_token: Pound(span),
                        style: AttrStyle::Outer,
                        bracket_token: Bracket(span),
                        meta: meta.clone(),
                    });
                }
            }
        }
        for attrs in [&mut *attrs, &mut added] {
            attrs.retain(|attr| {
                !is_own(attr)
                    && (all || include.contains(&attr.path()))
                    && !exclude.contains(&attr.path())
            });
        }
        added.extend(new);
    }
    if copied {
        for attr in attrs.iter_mut() {
            let lint = lints(slice::from_ref(attr)).next();
            if let Some(lint) = lint {
                *attr = parse_quote! { #lint };
            }
        }
    }
    attrs.extend(added);
}

#[cfg(test)]
mod tests {
    use darling::ast::NestedMeta;
    use proc_macro2::TokenStream;
    use quote::quote;

    use super::*;

    fn patch(original: TokenStream, options: TokenStream) -> TokenStream {
        let mut attrs = Attribute::parse_outer.parse2(original).unwrap();
        let args =
            AttributeArgs::from_list(&NestedMeta::parse_meta_list(options).unwrap()).unwrap();
        inherit(&mut attrs, [&args], true);
        quote!(#(#attrs)*)
    }

    #[test]
    fn attributes_select_originals_once_and_append_after_exclusions() {
        let output = patch(
            quote! {
                #[doc = "first"]
                #[derive(Clone, Debug)]
                #[doc = "second"]
                #[must_use]
                #[optionize(attrs(..))]
            },
            quote! {
                attrs(derive(Default), .., -derive),
                attrs(),
                attrs(+doc, +doc, doc = "added"),
            },
        );
        assert_eq!(
            output.to_string(),
            quote! {
                #[doc = "first"]
                #[doc = "second"]
                #[must_use]
                #[derive(Default)]
                #[doc = "added"]
            }
            .to_string()
        );
    }

    #[test]
    fn only_expectations_from_the_original_become_allowed_lints() {
        let original = quote! {
            #[expect(dead_code, reason = "not finished")]
            #[forbid(unused_mut)]
            #[warn(missing_docs)]
        };
        for (options, expected) in [
            (
                quote!(attrs(.., expect(dead_code))),
                quote! {
                    #[allow(dead_code, reason = "not finished")]
                    #[deny(unused_mut)]
                    #[warn(missing_docs)]
                    #[expect(dead_code)]
                },
            ),
            // The selectors refer to the attributes that the user has written.
            (
                quote!(attrs(+expect)),
                quote!(#[allow(dead_code, reason = "not finished")]),
            ),
            (
                quote!(attrs(.., -expect)),
                quote!(#[deny(unused_mut)] #[warn(missing_docs)]),
            ),
        ] {
            assert_eq!(
                patch(original.clone(), options).to_string(),
                expected.to_string()
            );
        }
    }

    #[test]
    fn attributes_match_full_paths_and_preserve_duplicate_originals() {
        let original = quote! {
            #[tool::flag(first)]
            #[flag(second)]
            #[::tool::flag(third)]
            #[tool::flag(first)]
        };
        let output = patch(original.clone(), quote!(attrs(+tool::flag, +missing)));
        assert_eq!(
            output.to_string(),
            quote!(#[tool::flag(first)] #[tool::flag(first)]).to_string()
        );
        let output = patch(original, quote!(attrs(.., -tool::flag)));
        assert_eq!(
            output.to_string(),
            quote!(#[flag(second)] #[::tool::flag(third)]).to_string()
        );
    }

    #[test]
    fn attributes_select_in_original_order_and_never_inherit_helpers() {
        let output = patch(
            quote! {
                #[doc = "first"]
                #[must_use]
                #[optionize(attrs(+optionize))]
                #[doc = "last"]
            },
            quote!(attrs(+must_use, +doc, +optionize, -missing)),
        );
        assert_eq!(
            output.to_string(),
            quote!(#[doc = "first"] #[must_use] #[doc = "last"]).to_string()
        );
    }

    #[test]
    fn attributes_treat_unprefixed_names_and_nested_tokens_as_opaque() {
        let output = patch(
            quote!(#[doc = "removed"]),
            quote! {
                attrs(except(prost), inherit(doc), attrs_remove(prost)),
                attrs(custom(+doc, -derive, ..), derive(Clone, Debug)),
            },
        );
        assert_eq!(
            output.to_string(),
            quote! {
                #[except(prost)]
                #[inherit(doc)]
                #[attrs_remove(prost)]
                #[custom(+doc, -derive, ..)]
                #[derive(Clone, Debug)]
            }
            .to_string()
        );
    }

    #[test]
    fn attributes_do_not_implicitly_inherit_or_deduplicate_additions() {
        let output = patch(
            quote!(#[doc = "removed"]),
            quote!(attrs(-missing, doc = "added", doc = "added")),
        );
        assert_eq!(
            output.to_string(),
            quote!(#[doc = "added"] #[doc = "added"]).to_string()
        );
    }

    #[test]
    fn attributes_reject_malformed_selectors_and_accumulate_literal_errors() {
        for options in [
            quote!(attrs(+)),
            quote!(attrs(-)),
            quote!(attrs(+derive(Clone))),
            quote!(attrs(-derive(Clone))),
            quote!(attrs(+doc = "text")),
            quote!(attrs(+doc -derive)),
            quote!(attrs(...)),
        ] {
            assert!(
                AttributeArgs::from_list(&NestedMeta::parse_meta_list(options.clone()).unwrap())
                    .is_err(),
                "accepted {options}"
            );
        }
        let errors = AttributeArgs::from_list(
            &NestedMeta::parse_meta_list(quote!(attrs("first", 2))).unwrap(),
        )
        .unwrap_err()
        .flatten()
        .into_iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>();
        assert_eq!(errors.len(), 2);
        assert!(errors.iter().all(|error| error.contains("literal")));
    }
}
