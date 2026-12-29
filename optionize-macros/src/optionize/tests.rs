use super::*;

mod snapshots;

fn errors(input: TokenStream) -> Vec<String> {
    parse(Crate::default(), input)
        .expect_err("invalid attributes must be rejected")
        .flatten()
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
            "`attrs` cannot be used when `object` or `subject` is specified",
        ),
        (
            quote!(subject = Config, attrs()),
            "`attrs` cannot be used when `object` or `subject` is specified",
        ),
        (
            quote!(object = Patch, partial(marked)),
            "`marked` cannot be used when `object` is specified",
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
        #[optionize(object = Patch, subject = Config, name = "{}Patch", attrs(), partial(marked))]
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
            #[optionize(with())]
            value: u32,
        }
    });
    assert_eq!(
        messages,
        [
            "`with` requires `as`",
            "`with` requires `from`, `into`, `try_from`, or `try_into`"
        ]
    );
}

#[test]
fn defaults_require_upgrading() {
    for partial in [quote!(partial), quote!(partial(marked))] {
        let messages = errors(quote! {
            #[optionize(#partial)]
            struct Config<Value> {
                #[optionize(default = |_| 1)]
                value: u32,
                #[optionize(skip, default)]
                other: Value,
            }
        });
        assert_eq!(
            messages, ["`default` requires `upgradable` when `partial` is specified"; 2],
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
            ["`default` requires `upgradable` when `partial` is specified"],
            "{partial}"
        );
    }

    let output = parse(
        Crate::default(),
        quote! {
            #[optionize(partial(upgradable), default)]
            struct Config {
                #[optionize(default = |_| 1)]
                value: u32,
                #[optionize(skip, default)]
                other: u32,
            }
        },
    );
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
fn defaults_reject_flattened_fields_and_the_legacy_skip_initializer() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(flatten, default)]
            value: u32,
        }
    });
    assert_eq!(messages, ["`default` cannot be used with `flatten`"]);

    let messages = errors(quote! {
        #[optionize(partial(upgradable))]
        struct Config {
            #[optionize(skip(upgrade = 7))]
            value: u32,
        }
    });
    assert_eq!(messages, ["Unknown field: `upgrade` at skip"]);
}

#[test]
fn conversion_functions_require_as_and_a_direction() {
    let messages = errors(quote! {
        struct Config {
            #[optionize(with(from = convert))]
            value: u32,
        }
    });
    assert_eq!(messages, ["`with` requires `as`"]);

    let messages = errors(quote! {
        struct Config {
            #[optionize(as = u64, with())]
            value: u32,
        }
    });
    assert_eq!(
        messages,
        ["`with` requires `from`, `into`, `try_from`, or `try_into`"]
    );
}

#[test]
fn conversion_functions_are_closures_with_one_parameter_or_paths() {
    for function in [
        quote!(|seconds, extra| seconds),
        quote!(|| 1),
        quote!("|seconds, extra| seconds"),
    ] {
        let messages = errors(quote! {
            struct Config {
                #[optionize(as = u64, with(from = #function))]
                value: u32,
            }
        });
        assert_eq!(
            messages,
            ["closure must take exactly one parameter at with/from"],
            "{function}"
        );
    }
    for function in [quote!(make()), quote!(move |seconds| seconds)] {
        let messages = errors(quote! {
            struct Config {
                #[optionize(as = u64, with(into = #function))]
                value: u32,
            }
        });
        assert_eq!(messages.len(), 1, "{function}: {messages:?}");
        assert!(
            messages[0].ends_with("at with/into"),
            "{function}: {messages:?}"
        );
    }
    // A string follows the same grammar.
    parse(
        Crate::default(),
        quote! {
            struct Config {
                #[optionize(as = u64, with(from = "Duration::from_secs", into = "|timeout| timeout.as_secs()"))]
                value: u32,
            }
        },
    )
    .unwrap();
}

#[test]
fn default_callbacks_are_closures_with_one_parameter_or_paths() {
    // On a field and on the struct.
    let inputs = |callback: &TokenStream| {
        [
            quote! {
                struct Config {
                    #[optionize(default = #callback)]
                    value: u32,
                }
            },
            quote! {
                #[optionize(default = #callback)]
                struct Config {
                    value: u32,
                }
            },
        ]
    };
    for callback in [quote!(|| 1), quote!(|object, extra| 1)] {
        for input in inputs(&callback) {
            assert_eq!(
                errors(input),
                ["closure must take exactly one parameter at default"],
                "{callback}"
            );
        }
    }
    for callback in [quote!(make()), quote!(move |_| 1)] {
        for input in inputs(&callback) {
            let messages = errors(input);
            assert_eq!(messages.len(), 1, "{callback}: {messages:?}");
            assert!(
                messages[0].ends_with("at default"),
                "{callback}: {messages:?}"
            );
        }
    }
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
                struct Config {
                    #[optionize(skip)]
                    value: u32,
                }
            ),
            "`skip` attribute is only allowed when `partial` is specified",
        ),
        (
            quote!(
                struct Config(#[optionize(name = "value")] u32);
            ),
            "`name` attribute cannot be used on unnamed fields",
        ),
        (
            quote!(
                #[optionize(partial(marked(name = marker)))]
                struct Config(u32);
            ),
            "`name` attribute cannot be used on unnamed structs",
        ),
    ];
    for (input, expected) in cases {
        let messages = errors(input.clone());
        assert_eq!(messages.len(), 1, "{input}: {messages:?}");
        assert!(messages[0].contains(expected), "{input}: {messages:?}");
    }
}

#[test]
fn subjects_reject_qualified_paths() {
    for subject in [
        quote!(<Concrete as Spec>::Config),
        quote!("<Concrete as Spec>::Config"),
    ] {
        let messages = errors(quote! {
            #[optionize(subject = #subject)]
            struct Patch {
                value: Option<u32>,
            }
        });
        assert_eq!(
            messages,
            ["`subject` cannot be a qualified path; name the struct or a type alias for it"],
            "{subject}"
        );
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
        assert_eq!(errors(input), ["Optionize can only be derived for structs"]);
    }
}

#[test]
fn only_objects_may_be_borrowed() {
    // A reference selects a borrowed object, but not a subject or a nested type.
    for (borrowed, accepted) in [
        (quote!(object = &Config), true),
        (quote!(object = "&'o Config"), true),
        (quote!(object = &mut Config), false),
        (quote!(object = "&mut Config"), false),
        (quote!(name = "&mut {}Raw"), false),
        (quote!(subject = &Config), false),
    ] {
        let input = quote!(
            #[optionize(#borrowed)]
            struct Config {
                value: u32,
            }
        );
        assert_eq!(
            parse(Crate::default(), input.clone()).is_ok(),
            accepted,
            "{input}"
        );
    }
    let input = quote!(
        #[optionize(object = &mut Config)]
        struct Config {
            value: u32,
        }
    );
    assert_eq!(
        errors(input),
        ["a borrowed object cannot be mutable at object"]
    );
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
                parse(Crate::default(), input.clone()).is_err(),
                "accepted invalid path: {input}"
            );
        }
    }
    // `as` accepts any type, so only values that are not types fail.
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
            parse(Crate::default(), input.clone()).is_err(),
            "accepted invalid type: {input}"
        );
    }
}

#[test]
fn converted_fields_accept_any_type() {
    for (value, expected) in [
        (quote!((u8, u16)), quote!(Option<(u8, u16)>)),
        (quote!([u8; 4]), quote!(Option<[u8; 4]>)),
        (quote!("&'static str"), quote!(Option<&'static str>)),
    ] {
        let output = parse(
            Crate::default(),
            quote! {
                struct Config {
                    #[optionize(as = #value)]
                    value: u32,
                }
            },
        )
        .unwrap();
        let output = parse2::<syn::File>(output).unwrap();
        let ty = output
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Struct(item) if item.ident == "ConfigOptional" => {
                    item.fields.iter().next().map(|field| &field.ty)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(quote!(#ty).to_string(), expected.to_string());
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
    let input = quote!(
        struct Config;
    );
    let error =
        proc(quote!(unknown), &input).expect_err("unknown macro arguments must be rejected");
    assert!(error.to_string().contains("Unknown field"));
}

#[test]
fn strip_keeps_everything_but_helper_attributes() {
    let output = strip(&quote! {
        #[optionize(name = "{}Patch")]
        #[derive(Debug)]
        struct Config {
            #[optionize(flatten)]
            #[doc = "kept"]
            value: u32,
        }
    });
    assert_eq!(
        output.to_string(),
        quote! {
            #[derive(Debug)]
            struct Config {
                #[doc = "kept"]
                value: u32,
            }
        }
        .to_string()
    );
}

#[test]
fn attributes_accumulate_replacements_and_clear_inherited_field_attributes() {
    let output = parse(
        Crate::default(),
        quote! {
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
        },
    )
    .unwrap();
    let output = parse2::<syn::File>(output).unwrap();
    let object = output
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(item) if item.ident == "ConfigOptional" => Some(item),
            _ => None,
        })
        .unwrap();
    let attrs = &object.attrs;
    assert_eq!(
        quote!(#(#attrs)*).to_string(),
        quote!(#[derive(Clone)] #[doc = "generated"]).to_string()
    );
    let mut fields = object.fields.iter();
    let attrs = &fields.next().unwrap().attrs;
    assert_eq!(
        quote!(#(#attrs)*).to_string(),
        quote!(#[doc = "inherited"]).to_string()
    );
    assert!(fields.next().unwrap().attrs.is_empty());
    let attrs = &fields.next().unwrap().attrs;
    assert_eq!(
        quote!(#(#attrs)*).to_string(),
        quote!(#[doc = "first"] #[doc = "second"]).to_string()
    );
}
