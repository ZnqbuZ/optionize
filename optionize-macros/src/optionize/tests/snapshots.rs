//! Writes the expansion of representative inputs, to compare refactors of the
//! macro against its previous output:
//!
//! ```sh
//! OPTIONIZE_SNAPSHOTS=/tmp/before cargo test -p optionize-macros snapshots -- --ignored
//! # change the macro
//! OPTIONIZE_SNAPSHOTS=/tmp/after cargo test -p optionize-macros snapshots -- --ignored
//! diff -r /tmp/before /tmp/after
//! ```
//!
//! The items inside the anonymous const are sorted, so only their order may
//! change without a difference. Spans are not compared; `check-diagnostics.py`
//! covers them.

use quote::{ToTokens, quote};
use std::fs;
use std::path::PathBuf;
use syn::{Expr, Item, Stmt};

use super::parse;

#[test]
#[ignore = "writes snapshots for a manual diff; set OPTIONIZE_SNAPSHOTS"]
fn snapshots() {
    let directory = PathBuf::from(
        std::env::var_os("OPTIONIZE_SNAPSHOTS").expect("OPTIONIZE_SNAPSHOTS names a directory"),
    );
    fs::create_dir_all(&directory).unwrap();
    let inputs = [
        (
            "plain",
            quote! { struct Config { host: String, port: u16 } },
        ),
        (
            "tuple",
            quote! { struct Pair(u8, #[optionize(flatten)] String); },
        ),
        ("unit", quote! { struct Unit; }),
        (
            "generics",
            quote! { struct Generic<'a, Value: Clone> where Value: Default { name: &'a str, value: Value } },
        ),
        (
            "marked",
            quote! {
                #[optionize(marked)]
                struct Marked<Value> { a: u8, #[optionize(skip)] marker: PhantomData<Value> }
            },
        ),
        (
            "partial",
            quote! {
                #[optionize(partial)]
                struct Partial { a: u8, #[optionize(skip)] b: u8 }
            },
        ),
        (
            "defaults",
            quote! {
                #[optionize(default)]
                struct Defaults {
                    #[optionize(default(|object| object.b.unwrap_or(1)))]
                    a: u8,
                    b: u8,
                    #[optionize(default)]
                    c: String,
                }
            },
        ),
        (
            "struct_default",
            quote! {
                #[optionize(default = Fallback { a: 1, b: 2 })]
                struct Fallback { a: u8, #[optionize(skip)] b: u8 }
            },
        ),
        (
            "nested",
            quote! {
                struct Nested {
                    #[optionize(nest = ChildOptional)]
                    wrapped: Child,
                    #[optionize(flatten, nest = ChildOptional)]
                    flattened: Child,
                }
            },
        ),
        (
            "converted",
            quote! {
                struct Converted {
                    #[optionize(as = Seconds)]
                    timeout: Duration,
                    #[optionize(as = u64, with(from = Duration::from_secs, into = |d| d.as_secs()))]
                    delay: Duration,
                }
            },
        ),
        (
            "fallible",
            quote! {
                struct Fallible {
                    name: String,
                    #[optionize(as = String, with(try_from = |raw: String| raw.parse::<u16>(), into = |port| port.to_string()))]
                    port: u16,
                    #[optionize(as = i64, with(try_from, into = i64::from))]
                    small: u8,
                    #[optionize(flatten, as = String, with(try_from = parse))]
                    flat: u16,
                    #[optionize(as = String, with(try_from = parse), default = 7)]
                    defaulted: u16,
                }
            },
        ),
        (
            "fallible_parent",
            quote! {
                struct Parent { label: u8, #[optionize(nest = FallibleOptional)] child: Fallible }
            },
        ),
        (
            "reverse",
            quote! {
                #[optionize(subject = model::Config)]
                struct ConfigPatch {
                    port: Option<u16>,
                    #[optionize(as = u16, with(from = |port| port.to_string(), try_into = |raw: String| raw.parse()))]
                    name: Option<String>,
                    #[optionize(nest = model::Child)]
                    child: Option<ChildPatch>,
                    #[optionize(name = "old")]
                    renamed: Option<u8>,
                }
            },
        ),
        (
            "object",
            quote! {
                #[optionize(object = "wire::{}Patch<Value>")]
                struct Existing<Value> { value: Value }
            },
        ),
        (
            "renamed",
            quote! {
                #[optionize(name = "{}Patch")]
                struct Renamed { #[optionize(name = "other")] a: u8 }
            },
        ),
        (
            "deprecated",
            quote! { struct Deprecated { #[deprecated] old: u8, new: u8 } },
        ),
        (
            "one_way",
            quote! {
                struct OneWay {
                    #[optionize(as = u64, with(from = Duration::from_secs))]
                    timeout: Duration,
                    #[optionize(nest)]
                    child: Child,
                }
            },
        ),
        (
            "compared",
            quote! {
                struct Compared {
                    #[optionize(as = u64, with(from = Duration::from_secs, eq = |d, raw| d.as_secs() == *raw))]
                    timeout: Duration,
                    #[optionize(flatten, as = u64, with(from = Duration::from_secs, eq = same))]
                    interval: Duration,
                }
            },
        ),
        (
            "optional_child",
            quote! {
                #[optionize(wrapped(attrs(.., serde(default))))]
                struct OptionalChild { #[optionize(nest)] child: Option<Child> }
            },
        ),
        (
            "borrowed",
            quote! {
                #[optionize(name = "&{}Raw")]
                struct Borrowed {
                    plain: String,
                    #[optionize(nest = ChildRaw)]
                    wrapped: Child,
                    #[optionize(flatten, nest = ChildRaw)]
                    flattened: Child,
                    #[optionize(as = String, with(try_from = |raw: &String| raw.parse::<u16>()))]
                    port: u16,
                    #[optionize(as = i64, with(try_from))]
                    small: u8,
                    #[optionize(as = u32)]
                    wide: Wide,
                    #[optionize(as = String, with(from = |raw: &String| raw.len()))]
                    length: usize,
                    #[optionize(default = 3)]
                    defaulted: u8,
                }
            },
        ),
        (
            "borrowed_infallible",
            quote! {
                #[optionize(name = "&{}Raw", default)]
                struct Simple { a: u8, #[optionize(nest = LeafRaw)] leaf: Leaf }
            },
        ),
        (
            "borrowed_object",
            quote! {
                #[optionize(object = "&'o wire::Config")]
                struct Wire<'o> {
                    #[optionize(as = String, with(from = String::as_str, into = |name| name.to_owned()))]
                    name: &'o str,
                }
            },
        ),
        (
            "borrowed_lifetime",
            quote! {
                #[optionize(name = "&'a {}Raw")]
                struct Named { a: u8 }
            },
        ),
        (
            "borrowed_collision",
            quote! {
                #[optionize(name = "&{}Raw")]
                struct Collision<'o> { a: &'o str }
            },
        ),
    ];
    for (name, input) in inputs {
        let output = parse(input).expect("the input expands");
        let file = syn::parse2::<syn::File>(output).expect("the expansion is a file");
        let mut lines = Vec::new();
        for item in file.items {
            match item {
                Item::Const(item) if item.ident == "_" => {
                    let Expr::Block(block) = *item.expr else {
                        unreachable!("the impls are wrapped in a block");
                    };
                    let mut inner = block
                        .block
                        .stmts
                        .iter()
                        .map(|stmt| match stmt {
                            Stmt::Item(item) => item.to_token_stream().to_string(),
                            _ => unreachable!("the block holds only items"),
                        })
                        .collect::<Vec<_>>();
                    inner.sort();
                    let attrs = &item.attrs;
                    lines.push(quote!(#(#attrs)* const _).to_string());
                    lines.extend(inner);
                }
                item => lines.push(item.to_token_stream().to_string()),
            }
        }
        let path = directory.join(format!("{name}.rs"));
        fs::write(path, lines.join("\n\n") + "\n").unwrap();
    }
}
