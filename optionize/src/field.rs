//! Copies of traits, for the bounds that generated code puts on the types of fields.
//!
//! Generated code cannot always use the original traits. An example is a struct with two fields
//! of the types `Child<'a>` and `Child<'b>`. To compare them, the implementation needs the
//! bounds `Child<'a>: PartialEq` and `Child<'b>: PartialEq`. When the compiler looks for the
//! bound that applies to one of the types, it ignores the lifetimes. So it finds two bounds,
//! cannot choose between them, and reports an error. A copy of the trait has the index of the
//! field as an additional parameter. The bounds are then `Child<'a>: PartialEq<0>` and
//! `Child<'b>: PartialEq<1>`, and only one of them applies to each field.
//!
//! A copy has the same name as the original, does the same, and is implemented for every type
//! that implements the original. The copies of traits from the standard library are in this
//! module. That of [`Retain`](crate::Retain), which only nested fields need, is next to the
//! original, in a module called `nested`.
//!
//! If a type lacks a trait, the compiler may report that it lacks the copy. The copies where
//! this happens have an error message that names the original.
//!
//! All functions of the copies start with `__optionize_`. When a user calls a method that does
//! not exist, the compiler suggests traits that have a method with this name or a similar one,
//! even hidden traits. The prefix keeps the copies out of these suggestions.

/// Copy of [`core::cmp::PartialEq`]. `retain` uses it to compare the value in a patch with the
/// value in the baseline.
#[doc(hidden)]
#[diagnostic::on_unimplemented(message = "can't compare `{Self}` with `{Self}`")]
pub trait PartialEq<const INDEX: usize> {
    fn __optionize_eq(&self, other: &Self) -> bool;
}

impl<const INDEX: usize, Value: core::cmp::PartialEq> PartialEq<INDEX> for Value {
    #[inline]
    fn __optionize_eq(&self, other: &Self) -> bool {
        self == other
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::*;

    #[test]
    fn partial_eq_distinguishes_fields_with_different_lifetimes() {
        fn both_equal<'s, 's_>(left: &(&'s str, &'s_ str), right: &(&'s str, &'s_ str)) -> bool
        where
            for<'s__> &'s str: PartialEq<0>,
            for<'s__> &'s_ str: PartialEq<1>,
        {
            let first = PartialEq::<0>::__optionize_eq(&left.0, &right.0);
            let second = PartialEq::<1>::__optionize_eq(&left.1, &right.1);
            first & second
        }

        let first = String::from("first");
        let second = String::from("second");
        let values = (first.as_str(), second.as_str());
        assert!(both_equal(&values, &values));
    }
}
