use super::*;

mod snapshots;

fn parse(input: TokenStream) -> Result<TokenStream> {
    Mapping::new(&Crate::default(), input).map(|mapping| mapping.emit())
}

fn errors(input: TokenStream) -> Vec<String> {
    parse(input)
        .expect_err("invalid attributes must be rejected")
        .into_iter()
        .map(|error| error.to_string())
        .collect()
}

#[test]
fn attributes_report_errors_on_fields_after_an_invalid_attribute() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(skip, flatten)]
            first: u32,
            #[optionize(name = "{}")]
            r#type: u32,
        }
    });
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[0].contains("`skip` can only be combined with `default`"));
    assert!(messages[1].contains("expected identifier") && messages[1].contains("`type`"));
}

#[test]
fn attributes_report_field_errors_after_an_invalid_struct_attribute() {
    let messages = errors(quote! {
        #[optionize(object = Patch, subject = Config)]
        struct Local {
            #[optionize(skip, flatten)]
            first: u32,
            #[optionize(unknown)]
            second: u32,
        }
    });
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages[0].contains("`subject` and `object` cannot be combined"));
    assert!(messages[1].contains("`skip` can only be combined with `default`"));
    assert!(messages[2].contains("Unknown field: `unknown`"));
}

#[test]
fn attributes_reject_conflicting_mapping_options() {
    let cases = [
        (
            quote!(object = Patch, subject = Config),
            "`subject` and `object` cannot be combined",
        ),
        (
            quote!(object = Patch, name = "{}Patch"),
            "`name` cannot be used when `object` or `subject` is specified",
        ),
        (
            quote!(subject = Config, name = "{}Patch"),
            "`name` cannot be used when `object` or `subject` is specified",
        ),
        (
            quote!(object = Patch, attrs()),
            "`attrs` cannot be used when `object` is specified",
        ),
        (
            quote!(object = Patch, marked),
            "`marked` cannot be used when `object` is specified",
        ),
        (
            quote!(object = Patch, wrapped(attrs())),
            "`wrapped` cannot be used when `object` is specified",
        ),
    ];
    for (options, expected) in cases {
        let messages = errors(quote! {
            #[optionize(#options)]
            struct Local { value: u32 }
        });
        assert_eq!(messages.len(), 1, "{options}: {messages:?}");
        assert!(messages[0].contains(expected), "{options}: {messages:?}");
    }
}

#[test]
fn attributes_report_all_independent_mapping_conflicts() {
    let messages = errors(quote! {
        #[optionize(object = Patch, subject = Config, name = "{}Patch", attrs(), marked)]
        struct Local { value: u32 }
    });
    assert_eq!(messages.len(), 4, "{messages:?}");
    for expected in [
        "`subject` and `object` cannot be combined",
        "`name` cannot be used",
        "`attrs` cannot be used",
        "`marked` cannot be used",
    ] {
        assert!(
            messages.iter().any(|message| message.contains(expected)),
            "{messages:?}"
        );
    }
}

#[test]
fn attributes_report_all_independent_field_conflicts() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(flatten, default, nest = Child, as = u8)]
            value: u32,
        }
    });
    assert_eq!(
        messages,
        [
            "`default` cannot be used with `flatten`",
            "`as` cannot be used with `nest`",
        ]
    );

    let messages = errors(quote! {
        struct Config {
            #[optionize(with(from = convert, try_from = convert))]
            value: u32,
        }
    });
    assert_eq!(
        messages,
        [
            "`with` requires `as`",
            "`try_from` cannot be combined with `from`",
        ]
    );
}

#[test]
fn defaults_require_upgrading() {
    for partial in [quote!(partial), quote!(partial, marked)] {
        let messages = errors(quote! {
            #[optionize(#partial)]
            struct Config<Value> {
                #[optionize(default = 1)]
                value: u32,
                #[optionize(skip, default)]
                other: Value,
            }
        });
        assert_eq!(
            messages, ["`default` cannot be used with `partial`"; 2],
            "{partial}"
        );

        let messages = errors(quote! {
            #[optionize(#partial, default)]
            struct Config {
                value: u32,
            }
        });
        assert_eq!(
            messages,
            ["`default` cannot be used with `partial`"],
            "{partial}"
        );
    }

    let output = parse(quote! {
        #[optionize(default)]
        struct Config {
            #[optionize(default = 1)]
            value: u32,
            #[optionize(skip, default)]
            other: u32,
        }
    });
    assert!(output.is_ok());
}

#[test]
fn skip_rejects_combinations_with_other_field_options() {
    for option in [
        quote!(flatten),
        quote!(nest = ChildPatch),
        quote!(as = Child),
        quote!(with(from = convert)),
        quote!(name = "renamed"),
        quote!(attrs()),
    ] {
        let messages = errors(quote! {
            #[optionize(partial)]
            struct Config {
                #[optionize(skip, #option)]
                value: u32,
            }
        });
        assert_eq!(messages.len(), 1, "{option}: {messages:?}");
        assert!(
            messages[0].contains("`skip` can only be combined with `default`"),
            "{option}: {messages:?}"
        );
    }
}

#[test]
fn defaults_reject_flattened_fields() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(flatten, default)]
            value: u32,
        }
    });
    assert_eq!(messages, ["`default` cannot be used with `flatten`"]);
}

#[test]
fn skip_accepts_no_options() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(skip(upgrade = 7))]
            value: u32,
        }
    });
    assert_eq!(messages, ["Unknown field: `upgrade`"]);
}

#[test]
fn conversion_functions_require_as() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(with(from = convert))]
            value: u32,
        }
    });
    assert_eq!(messages, ["`with` requires `as`"]);

    // Each function is optional, so there may also be none.
    let output = parse(quote! {
        struct Config {
            #[optionize(as = u64, with())]
            value: u32,
        }
    });
    assert!(output.is_ok());
}

#[test]
fn functions_follow_their_clause() {
    for (option, expected) in [
        (quote!(from), "Unexpected meta-item format `word`"),
        (
            quote!(from()),
            "unexpected end of input, expected an expression",
        ),
        (
            quote!(from(where Value: Clone)),
            "unexpected end of input, expected an expression",
        ),
        (
            quote!(from(where Value: Clone, |raw| raw, |raw| raw)),
            "unexpected token",
        ),
    ] {
        let errors = errors(quote! {
            struct Config<Value> {
                #[optionize(as = u8, with(#option))]
                value: Value,
            }
        });
        assert!(
            errors.len() == 1 && errors[0].contains(expected),
            "{errors:?}"
        );
    }
}

/// With `subject = ...`, the type of a field is the nested object. The macro cannot find out which
/// subject belongs to it.
#[test]
fn nested_objects_need_the_type_of_their_subject() {
    let messages = errors(quote! {
        #[optionize(subject = Parent)]
        struct ParentPatch {
            #[optionize(nest)]
            wrapped: Option<ChildPatch>,
            #[optionize(flatten, nest)]
            flattened: ChildPatch,
            #[optionize(nest = Child)]
            named: Option<ChildPatch>,
        }
    });
    assert_eq!(
        messages,
        ["`nest` requires the type of the field in the subject when `subject` is specified"; 2]
    );
}

#[test]
fn converted_fields_reject_nesting() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(nest = ChildOptional, as = Child)]
            value: Child,
        }
    });
    assert_eq!(messages, ["`as` cannot be used with `nest`"]);
}

#[test]
fn attributes_reject_options_in_incompatible_struct_shapes() {
    let cases = [
        (
            quote!(
                struct Config(#[optionize(name = "value")] u32);
            ),
            "`name` attribute cannot be used on unnamed fields",
        ),
        (
            quote!(
                #[optionize(marked(name = marker))]
                struct Config(u32);
            ),
            "`name` attribute cannot be used on unnamed structs",
        ),
        (
            quote!(
                #[optionize(object = Patch)]
                struct Config {
                    #[optionize(attrs(doc = "text"))]
                    value: u32,
                }
            ),
            "`attrs` cannot be used when `object` is specified",
        ),
    ];
    for (input, expected) in cases {
        let messages = errors(input.clone());
        assert_eq!(messages.len(), 1, "{input}: {messages:?}");
        assert!(messages[0].contains(expected), "{input}: {messages:?}");
    }
}

#[test]
fn optionized_rejects_enums_and_unions() {
    for input in [
        quote!(
            enum Config {
                Value,
            }
        ),
        quote!(union Config { value: u32 }),
    ] {
        assert_eq!(
            errors(input),
            ["`optionized` can only be applied to structs"]
        );
    }
}

#[test]
fn only_objects_may_be_borrowed() {
    // `&` is allowed in front of an object, but not in front of a subject or a nested type.
    for (borrowed, accepted) in [
        (quote!(object = &Config), true),
        (quote!(object = "&'o Config"), true),
        (quote!(object = &mut Config), false),
        (quote!(object = "&mut Config"), false),
        (quote!(name = "&mut {}Raw"), false),
        (quote!(object = &&Config), false),
        (quote!(name = "&&{}Raw"), false),
        (quote!(name = "&{}Raw<T>"), false),
        (quote!(subject = &Config), false),
    ] {
        let input = quote!(
            #[optionize(#borrowed)]
            struct Config {
                value: u32,
            }
        );
        assert_eq!(parse(input.clone()).is_ok(), accepted, "{input}");
    }
    let input = quote!(
        #[optionize(object = &mut Config)]
        struct Config {
            value: u32,
        }
    );
    assert_eq!(errors(input), ["a borrowed object cannot be mutable"]);
}

#[test]
fn type_arguments_reject_non_paths_and_malformed_strings() {
    for value in [
        quote!(123),
        quote!(false),
        quote!((first, second)),
        quote!(factory()),
        quote!("model::"),
        quote!("model::Config<"),
    ] {
        for input in [
            quote!(
                #[optionize(object = #value)]
                struct Config {
                    value: u32,
                }
            ),
            quote!(
                #[optionize(subject = #value)]
                struct Patch {
                    value: Option<u32>,
                }
            ),
            quote!(
                struct Config {
                    #[optionize(nest = #value)]
                    value: Child,
                }
            ),
        ] {
            assert!(
                parse(input.clone()).is_err(),
                "accepted invalid path: {input}"
            );
        }
    }
    // `as` accepts every type, but not a value that is no type.
    for value in [
        quote!(123),
        quote!(false),
        quote!(factory()),
        quote!("model::"),
        quote!("model::Config<"),
    ] {
        let input = quote!(
            struct Config {
                #[optionize(as = #value)]
                value: u32,
            }
        );
        assert!(
            parse(input.clone()).is_err(),
            "accepted invalid type: {input}"
        );
    }
}

/// Returns the text of `tokens` without spaces. Where the spaces are depends on how the tokens
/// were created, so tests cannot compare them.
fn compact(tokens: impl quote::ToTokens) -> String {
    quote!(#tokens).to_string().replace(' ', "")
}

/// Returns the declaration of the object from the output of the macro. It is the last struct
/// there, since the declaration of the subject comes before it.
fn object(input: TokenStream) -> syn::ItemStruct {
    let output = parse(input).unwrap();
    let output = parse2::<syn::File>(output).unwrap();
    let object = output.items.into_iter().rev().find_map(|item| match item {
        syn::Item::Struct(item) => Some(item),
        _ => None,
    });
    object.unwrap()
}

/// Returns the attributes of each field of `object`.
fn field_attributes(object: &syn::ItemStruct) -> Vec<String> {
    let attributes = object.fields.iter().map(|field| {
        let attrs = &field.attrs;
        compact(quote!(#(#attrs)*))
    });
    attributes.collect()
}

#[test]
fn converted_fields_accept_any_type() {
    for (Type, Expected) in [
        (quote!((u8, u16)), quote!(Option<(u8, u16)>)),
        (quote!([u8; 4]), quote!(Option<[u8; 4]>)),
        (quote!("&'static str"), quote!(Option<&'static str>)),
    ] {
        let object = object(quote! {
            struct Config {
                #[optionize(as = #Type)]
                value: u32,
            }
        });
        let field = object.fields.iter().next().unwrap();
        assert_eq!(compact(&field.ty), compact(Expected));
    }
}

#[test]
fn only_fields_with_a_lifetime_name_copies_of_the_traits() {
    let expand = |lifetime: TokenStream| {
        let output = parse(quote! {
            #[optionize(name = "&{}Raw")]
            struct Config<'v, Value> {
                #[optionize(nest)]
                nested: Child<#lifetime Value>,
                // Only the type in the object contains the lifetime.
                #[optionize(as = Raw::<#lifetime Value>)]
                converted: Field<Value>,
                #[optionize(default)]
                plain: Field<#lifetime Value>,
            }
        });
        compact(output.unwrap())
    };
    let (without, with) = (expand(quote!()), expand(quote!('v,)));
    for name in [
        "Downgrade",
        "Merge",
        "TryPatch",
        "Patch",
        "Upgrade",
        "From",
        "Default",
        "Clone",
        "PartialEq",
    ] {
        let copy = format!("__private::field::{name}<");
        assert!(!without.contains(&copy), "{name}: {without}");
        assert!(with.contains(&copy), "{name}: {with}");
    }
}

#[test]
fn attributes_reject_unknown_options_and_literal_attribute_entries() {
    for input in [
        quote!(
            #[optionize(unknown)]
            struct Config;
        ),
        quote!(
            struct Config {
                #[optionize(unknown)]
                value: u32,
            }
        ),
        quote!(
            #[optionize(attrs("invalid"))]
            struct Config;
        ),
    ] {
        assert_eq!(errors(input).len(), 1);
    }
}

#[test]
fn an_invalid_argument_leaves_the_others_and_the_struct_alone() {
    let expand = |args| {
        compact(proc(
            args,
            quote! {
                struct Config {
                    #[optionize(flatten)]
                    value: u32,
                }
            },
        ))
    };
    let expected = expand(quote!(crate = patches));
    for args in [
        quote!(crate = patches, unknown),
        quote!(unknown = 1, crate = patches),
    ] {
        let output = expand(args);
        let error = output.strip_prefix(&expected).expect(&output);
        assert!(error.contains("Unknownfield:`unknown`"), "{error}");
    }
}

#[test]
fn attributes_accumulate_replacements_and_clear_inherited_field_attributes() {
    let object = object(quote! {
        #[optionize(attrs(derive(Clone)), attrs(doc = "generated"))]
        #[derive(Debug)]
        struct Config {
            #[doc = "inherited"]
            inherited: u32,
            #[doc = "removed"]
            #[optionize(attrs())]
            cleared: u32,
            #[doc = "original"]
            #[optionize(attrs(doc = "first"), attrs(doc = "second"))]
            replaced: u32,
        }
    });
    let attrs = &object.attrs;
    assert_eq!(
        compact(quote!(#(#attrs)*)),
        compact(quote!(#[derive(Clone)] #[doc = "generated"]))
    );
    assert_eq!(
        field_attributes(&object),
        [
            compact(quote!(#[doc = "inherited"])),
            String::new(),
            compact(quote!(#[doc = "first"] #[doc = "second"])),
        ]
    );
}

#[test]
fn wrapped_attributes_apply_before_those_of_the_field() {
    let object = object(quote! {
        #[optionize(wrapped(attrs(.., -old), attrs(new)))]
        struct Config {
            #[doc = "original"]
            #[old]
            inherited: u32,
            #[doc = "original"]
            #[optionize(attrs(.., doc = "own"))]
            extended: u32,
            #[doc = "original"]
            #[optionize(attrs(.., -new, doc = "own"))]
            excluded: u32,
            #[doc = "original"]
            #[optionize(attrs(doc = "own"))]
            replaced: u32,
            #[old]
            #[optionize(flatten)]
            flattened: u32,
        }
    });
    assert_eq!(
        field_attributes(&object),
        [
            compact(quote!(#[doc = "original"] #[new])),
            compact(quote!(#[doc = "original"] #[new] #[doc = "own"])),
            compact(quote!(#[doc = "original"] #[doc = "own"])),
            compact(quote!(#[doc = "own"])),
            compact(quote!(#[old])),
        ]
    );
}

#[test]
fn expectations_only_change_if_the_object_is_a_copy() {
    // Every `expect` that the user has written for the object stays, also the one in `wrapped`,
    // from which the `attrs` of the field selects again.
    let written = quote!(#[expect(on_every_field)] #[expect(on_this_field)]);
    let options = quote!(wrapped(attrs(.., expect(on_every_field))));
    let field = quote! {
        #[expect(on_the_original)]
        #[optionize(attrs(.., expect(on_this_field)))]
    };
    for (input, original) in [
        (
            quote! {
                #[optionize(#options)]
                struct Config { #field value: u32 }
            },
            quote!(#[allow(on_the_original)]),
        ),
        // The annotated struct is the object itself, so there is no copy.
        (
            quote! {
                #[optionize(subject = Config, #options)]
                struct Patch { #field value: Option<u32> }
            },
            quote!(#[expect(on_the_original)]),
        ),
    ] {
        assert_eq!(
            field_attributes(&object(input)),
            [compact(quote!(#original #written))]
        );
    }
}

#[test]
fn attributes_apply_to_declared_objects() {
    let object = object(quote! {
        #[optionize(subject = model::Config, attrs(.., -old, new), wrapped(attrs(.., new)))]
        #[old]
        #[derive(Debug)]
        struct Patch {
            wrapped: Option<u32>,
            #[optionize(flatten)]
            flattened: u32,
        }
    });
    let attrs = &object.attrs;
    assert_eq!(
        compact(quote!(#(#attrs)*)),
        compact(quote!(#[derive(Debug)] #[new]))
    );
    assert_eq!(
        field_attributes(&object),
        [compact(quote!(#[new])), String::new()]
    );
}
