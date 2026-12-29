use proc_macro2::TokenStream;

use crate::optionize::common::pqs;
use crate::optionize::mapping::{Mapping, Side, Sides, Types, Value};
use crate::optionize::utils::span;

impl Mapping {
    pub fn retain(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            Subject, Object, ..
        } = &self.types;
        self.implement(
            &self.params.base,
            q! { #krate::Retain<#Subject> for #Object },
            [],
            q! {
                type Object = Self;

                #[inline]
                fn retain(
                    &mut self,
                    baseline: &(impl #krate::Baseline<#Subject, Self> + ?::core::marker::Sized),
                ) -> bool {
                    #krate::Baseline::trim(baseline, self)
                }
            },
        )
    }

    /// Generates two implementations of `Baseline`: one for the subject, and one for the
    /// object.
    pub fn baseline(&self) -> TokenStream {
        let krate = &self.krate;
        let Types {
            Subject, Object, ..
        } = &self.types;
        [Side::Subject, Side::Object].map(|baseline| {
            // For each field, code that removes the update if the baseline already has the
            // value, and sets `remains` to true if the update is still there after that.
            let fields = self.managed().map(|field| {
                span!(field.span);
                // An expression that is true if `value`, the update in the patch, equals
                // `baseline`, the value in the baseline. `None` if the two cannot be compared.
                let same = {
                    let (Type, index) = (&field.Type, field.traits.index);
                    // Always call the copy of `PartialEq` here. If the field is a function
                    // pointer, a direct call of `PartialEq::eq` triggers the lint
                    // `unpredictable_function_pointer_comparisons` in the user's crate.
                    let equal = q! { #krate::__private::field::PartialEq::<#index>::__optionize_eq(&*value, baseline) };
                    match &field.managed.value {
                        Value::Plain => Some(equal),
                        Value::Nested(Nest) => {
                            let Baseline = baseline.pick(Type, Nest);
                            Some(q! { !<#Nest as #krate::__private::field::Retain<#index, #Type, #Baseline>>::__optionize_retain(value, baseline) })
                        }
                        Value::Converted(_) => field.managed.comparison().map(|(conversion, eq)| match baseline {
                            Side::Object => equal,
                            Side::Subject => field.call(
                                &eq.code,
                                {
                                    let (Own, Other) = Sides {
                                        subject: Type,
                                        object: &conversion.Object,
                                    }
                                    .relative(self.side);
                                    q! { fn(&#Own, &#Other) -> bool }
                                },
                                {
                                    let (own, other) = Sides {
                                        subject: q! { baseline },
                                        object: q! { &*value },
                                    }
                                    .relative(self.side);
                                    q! { #own, #other }
                                },
                            ),
                        }),
                    }
                };
                let member = &field.member.object;
                let own = baseline.pick(&field.member.subject, member);
                match (field.managed.wrapped, same) {
                    (true, Some(same)) => {
                        // The subject has a value for every field. The object only has one if
                        // it has an update for the field.
                        let baseline = baseline.pick(
                            q! { Option::Some(&self.#own) },
                            q! { self.#own.as_ref() },
                        );
                        q! {
                            if let (Option::Some(value), Option::Some(baseline)) =
                                (patch.#member.as_mut(), #baseline)
                                && #same
                            {
                                patch.#member = Option::None;
                            }
                            remains |= patch.#member.is_some();
                        }
                    }
                    (true, None) => q! { remains |= patch.#member.is_some(); },
                    // A flattened field cannot be set to `None`, so the update stays in the
                    // patch even if the baseline already has the value.
                    (false, Some(same)) => q! {
                        let (value, baseline) = (&mut patch.#member, &self.#own);
                        remains |= !#same;
                    },
                    (false, None) => q! { remains = true; },
                }
            });

            span!(self.span);
            self.implement(
                &self.params.base,
                {
                    let Owner = baseline.pick(Subject, Object);
                    q! { #krate::Baseline<#Subject, #Object> for #Owner }
                },
                // The bounds that are necessary to compare the fields. They have a `for<'v>`,
                // so that it is no error if a type cannot be compared. The struct then just
                // does not implement `Baseline`. See `Hidden::binder`.
                self.managed().flat_map(|field| {
                    let (Type, index, span) = (&field.Type, field.traits.index, field.span);
                    let binder = &self.hidden.binder;
                    let PartialEq = field
                        .traits
                        .disambiguate(pqs! { span => ::core::cmp::PartialEq });
                    match &field.managed.value {
                        Value::Plain => vec![pqs! { span => for<#binder> #Type: #PartialEq }],
                        Value::Nested(Nest) => {
                            let Baseline = baseline.pick(Type, Nest);
                            vec![pqs! { span =>
                                for<#binder> #Nest: #krate::__private::field::Retain<#index, #Type, #Baseline>
                            }]
                        }
                        // If the baseline is another object, both values have the type of the
                        // object, and are compared with `PartialEq`. If the baseline is the
                        // subject, they have different types, and are compared with the
                        // function in `with(eq = ...)`.
                        Value::Converted(_) => match field.managed.comparison() {
                            Some((conversion, with)) => {
                                let Object = &conversion.Object;
                                baseline.pick(
                                    with.bounds.clone(),
                                    vec![pqs! { span => for<#binder> #Object: #PartialEq }],
                                )
                            }
                            None => Vec::new(),
                        },
                    }
                }),
                q! {
                    #[inline]
                    fn trim(&self, patch: &mut #Object) -> bool {
                        let mut remains = false;
                        #(#fields)*
                        remains
                    }
                },
            )
        })
        .into_iter()
        .collect()
    }
}
