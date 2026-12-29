/// Removes the updates from a patch that make no difference, compared with a [`Baseline`] such
/// as the current subject or a patch that was sent before.
///
/// The macro implements this trait for every object, even if its fields do not implement
/// `PartialEq`. In that case, there is no [`Baseline`] to call it with. If you write a patch by
/// hand, you only need this trait to compare the patch.
pub trait Retain<Subject> {
    /// The object that the baselines have to know: `retain` takes every
    /// `Baseline<Subject, Object>`.
    ///
    /// The macro always uses the object itself. A patch that you write by hand can use an
    /// object that the macro generates. Its `retain` then moves its updates into such an
    /// object, calls `retain` on that, and takes back what remains. This way, the patch can be
    /// compared with everything that is a baseline of the generated object.
    type Object;

    /// Removes the updates that `baseline` already has. Returns `true` if any update remains,
    /// and `false` if the whole patch can be omitted.
    fn retain(&mut self, baseline: &(impl Baseline<Subject, Self::Object> + ?Sized)) -> bool;
}

/// A type that an `Object` can be compared with, because it knows the values of some or all
/// fields of the `Subject`.
///
/// The macro implements it for the subject, which knows every field, and for the object, which
/// only knows the fields for which it has an update. You can implement it for any other type
/// that knows some of the fields. If the baseline does not know a field, the patch keeps its
/// update.
///
/// If the baseline already has the value of an update, the field in the patch becomes `None`.
/// This differs for some fields:
///
/// - A flattened field cannot become `None` and keeps its value, but does not count as a
///   remaining update.
/// - A nested object is compared field by field, and becomes `None` if no update remains in it.
/// - A converted field always keeps its update, unless `with(eq = ...)` says how to compare it.
/// - Skipped fields are ignored.
///
/// Neither the baseline nor the patch is cloned.
///
/// The implementations of the macro require that the compared fields implement `PartialEq`. No
/// other operation requires this.
#[diagnostic::on_unimplemented(
    message = "`{Object}` cannot be compared with `{Self}`",
    label = "not a baseline of `{Object}`",
    note = "`{Self}` must implement `Baseline<{Subject}, {Object}>`"
)]
pub trait Baseline<Subject, Object> {
    /// Removes the updates from `patch` that `self` already has. Returns `true` if any update
    /// remains.
    fn trim(&self, patch: &mut Object) -> bool;
}

/// For nested fields of the type `Option<Child>`.
impl<Subject, Patch: Retain<Subject>> Retain<Option<Subject>> for Option<Patch> {
    type Object = Self;

    fn retain(&mut self, baseline: &(impl Baseline<Option<Subject>, Self> + ?Sized)) -> bool {
        baseline.trim(self)
    }
}

/// For nested fields of the type `Option<Child>`.
///
/// `Known` is the subject or the object. This cannot be split into one implementation for each
/// of them, because the compiler would consider the two as overlapping.
impl<Subject, Patch, Known> Baseline<Option<Subject>, Option<Patch>> for Option<Known>
where
    Patch: Retain<Subject>,
    Known: Baseline<Subject, Patch::Object>,
{
    fn trim(&self, patch: &mut Option<Patch>) -> bool {
        match (self, patch) {
            (Some(known), Some(patch)) => patch.retain(known),
            (None, None) => false,
            // If the baseline is `None`, the patch creates the subject and needs all of its
            // fields for that. If the patch is `None`, it removes the subject. Either way, the
            // whole patch remains.
            _ => true,
        }
    }
}

/// The copy of [`Retain`] for bounds on nested objects. [`crate::field`] explains why copies
/// are needed.
pub mod nested {
    use super::Baseline;

    /// Copy of [`Retain`](super::Retain). `Known` is the type of the baseline.
    ///
    /// The baseline is a parameter of the trait here, not of the function, so that the bound
    /// `Known: Baseline<Subject, Object::Object>` is in the implementation below. If generated
    /// code had to state this bound, it would have to name the associated type
    /// `<Child as Retain<Config>>::Object`. In some cases, the compiler replaces this by the
    /// actual type when it checks the bounds, but not when it checks the body of the function.
    /// It then considers them as two different types and reports an error. This happens if
    /// `Child` has type parameters and is an associated type itself, such as
    /// `<Field as Optional>::Value`; see [`Optional`](crate::types::Optional).
    #[doc(hidden)]
    pub trait Retain<const INDEX: usize, Subject, Known> {
        fn __optionize_retain(&mut self, baseline: &Known) -> bool;
    }

    impl<const INDEX: usize, Subject, Known, Object> Retain<INDEX, Subject, Known> for Object
    where
        Known: Baseline<Subject, Object::Object>,
        Object: super::Retain<Subject>,
    {
        #[inline]
        fn __optionize_retain(&mut self, baseline: &Known) -> bool {
            self.retain(baseline)
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::*;
    use crate::types::Optional;
    use crate::{Comparable, Downgrade, Merge};

    struct Config<Value> {
        value: Value,
    }

    struct ConfigPatch<Value> {
        value: Option<Value>,
    }

    impl<Value> Baseline<Config<Value>, Self> for ConfigPatch<Value>
    where
        for<'v> Value: PartialEq,
    {
        fn trim(&self, patch: &mut Self) -> bool {
            if let (Some(value), Some(baseline)) = (&patch.value, &self.value)
                && value == baseline
            {
                patch.value = None;
            }
            !patch.is_empty()
        }
    }

    impl<Value> Baseline<Config<Value>, ConfigPatch<Value>> for Config<Value>
    where
        for<'v> Value: PartialEq,
    {
        fn trim(&self, patch: &mut ConfigPatch<Value>) -> bool {
            patch.value.take_if(|value| *value == self.value);
            !patch.is_empty()
        }
    }

    impl<Value> Downgrade<ConfigPatch<Value>> for Config<Value> {
        fn downgrade<_Object>(self) -> ConfigPatch<Value> {
            ConfigPatch {
                value: Some(self.value),
            }
        }
    }

    impl<Value> Merge<Config<Value>> for ConfigPatch<Value> {
        fn is_empty(&self) -> bool {
            self.value.is_none()
        }

        fn merge(&mut self, other: Self) {
            if other.value.is_some() {
                self.value = other.value;
            }
        }
    }

    impl<Value> Retain<Config<Value>> for ConfigPatch<Value> {
        type Object = Self;

        fn retain(&mut self, baseline: &(impl Baseline<Config<Value>, Self> + ?Sized)) -> bool {
            baseline.trim(self)
        }
    }

    fn trim<Patch, Current, Subject>(patch: &mut Patch, baseline: &Current) -> bool
    where
        Patch: Retain<Subject>,
        Current: Baseline<Subject, Patch::Object>,
    {
        patch.retain(baseline)
    }

    #[test]
    fn retain_accepts_borrowed_non_clone_values_through_generic_bounds() {
        #[derive(Debug, PartialEq)]
        struct Value<'s>(&'s str);

        let owned = String::from("borrowed");
        let baseline = Config {
            value: Value(&owned),
        };
        let mut patch = ConfigPatch {
            value: Some(Value(&owned)),
        };
        assert!(!trim(&mut patch, &baseline));
        assert_eq!(patch.value, None);
        assert_eq!(baseline.value, Value(&owned));

        let baseline = ConfigPatch { value: None };
        patch.value = Some(Value(&owned));
        assert!(trim(&mut patch, &baseline));
        assert_eq!(patch.value, Some(Value(&owned)));
    }

    #[test]
    fn comparable_bound_includes_the_object_and_the_subject() {
        fn trim<Subject: Comparable<Patch>, Patch>(
            patch: &mut Patch,
            sent: &Patch,
            current: &Subject,
        ) -> [bool; 2] {
            [patch.retain(sent), patch.retain(current)]
        }

        let owned = String::from("borrowed");
        let config = || Config {
            value: owned.as_str(),
        };
        let patch = |value| ConfigPatch { value };
        for (sent, expected) in [(Some(&*owned), [false, false]), (None, [true, false])] {
            let mut update = config().downgrade();
            assert_eq!(trim(&mut update, &patch(sent), &config()), expected);
            assert!(update.value.is_none());
        }
    }

    #[test]
    fn retain_accepts_nested_bounds_with_normalized_field_aliases() {
        // Use the same `for<..>` bounds as the generated implementations.
        #[allow(unused_lifetimes)]
        fn trim_two<Value>(
            first: &mut ConfigPatch<Value>,
            second: &mut <Option<ConfigPatch<Value>> as Optional>::Value,
            baseline: &Config<Value>,
        ) -> bool
        where
            for<'v> ConfigPatch<Value>: nested::Retain<0, Config<Value>, Config<Value>>,
            for<'v> <Option<ConfigPatch<Value>> as Optional>::Value:
                nested::Retain<1, Config<Value>, Config<Value>>,
        {
            let first = nested::Retain::<0, Config<Value>, _>::__optionize_retain(first, baseline);
            let second =
                nested::Retain::<1, Config<Value>, _>::__optionize_retain(second, baseline);
            first | second
        }

        let owned = String::from("borrowed");
        let baseline = Config {
            value: owned.as_str(),
        };
        let mut first = ConfigPatch {
            value: Some(owned.as_str()),
        };
        let mut second = ConfigPatch {
            value: Some(owned.as_str()),
        };
        assert!(!trim_two(&mut first, &mut second, &baseline));
        assert!(first.value.is_none());
        assert!(second.value.is_none());
    }
}
