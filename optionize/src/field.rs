//! Copies of traits, for the bounds that generated code puts on the types of fields.
//!
//! Generated code cannot always use the original traits. An example is a struct with two fields
//! of the types `Child<'a>` and `Child<'b>` that are filled with their defaults. The
//! implementation needs the bounds `Child<'a>: Default` and `Child<'b>: Default`. When the
//! compiler looks for the bound that applies to one of the types, it ignores the lifetimes. So
//! it finds two bounds, cannot choose between them, and reports an error. A copy of the trait
//! has the index of the field as an additional parameter. The bounds are then
//! `Child<'a>: Default<0>` and `Child<'b>: Default<1>`, and only one of them applies to each
//! field.
//!
//! A copy has the same name as the original, does the same, and is implemented for every type
//! that implements the original. The copies of traits from the standard library are in this
//! module. The traits of this crate only need copies for nested fields. These are next to the
//! original, in a module called `nested`.
//!
//! If a type lacks a trait, the compiler may report that it lacks the copy. The copies where
//! this happens have an error message that names the original.
//!
//! All functions of the copies start with `__optionize_`. When a user calls a method that does
//! not exist, the compiler suggests traits that have a method with this name or a similar one,
//! even hidden traits. The prefix keeps the copies out of these suggestions.

use alloc::boxed::Box;
use core::error::Error;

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

/// Copy of [`core::convert::TryFrom`], for fields with `with(try_from)`.
///
/// It returns the error as the `Box<dyn Error>` that
/// [`ErrorKind::Convert`](crate::ErrorKind::Convert) stores. So the error type of the original
/// need not implement [`Error`], as long as it converts into the box, like `anyhow::Error`
/// does.
///
/// The conversion into the box happens here and not in the generated code, because that would
/// then need a bound on `<Field as TryFrom<Raw>>::Error`. The copy of
/// [`Retain`](crate::retain::nested::Retain) explains the problem with bounds on associated
/// types.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the trait bound `{Self}: TryFrom<{Value}>` is not satisfied"
)]
pub trait TryFrom<const INDEX: usize, Value>: Sized {
    fn __optionize_try_from(value: Value) -> Result<Self, Box<dyn Error + Send + Sync>>;
}

impl<const INDEX: usize, Value, Converted> TryFrom<INDEX, Value> for Converted
where
    Converted: core::convert::TryFrom<Value, Error: Into<Box<dyn Error + Send + Sync>>>,
{
    #[inline]
    fn __optionize_try_from(value: Value) -> Result<Self, Box<dyn Error + Send + Sync>> {
        Self::try_from(value).map_err(Into::into)
    }
}

/// Copy of [`core::convert::From`], for fields with `as`.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the trait bound `{Self}: From<{Value}>` is not satisfied"
)]
pub trait From<const INDEX: usize, Value> {
    fn __optionize_from(value: Value) -> Self;
}

impl<const INDEX: usize, Value, Converted> From<INDEX, Value> for Converted
where
    Converted: core::convert::From<Value>,
{
    #[inline]
    fn __optionize_from(value: Value) -> Self {
        Self::from(value)
    }
}

/// Copy of [`core::default::Default`]. Upgrading uses it to fill a missing field.
#[doc(hidden)]
#[diagnostic::on_unimplemented(message = "the trait bound `{Self}: Default` is not satisfied")]
pub trait Default<const INDEX: usize> {
    fn __optionize_default() -> Self;
}

impl<const INDEX: usize, Value: core::default::Default> Default<INDEX> for Value {
    #[inline]
    fn __optionize_default() -> Self {
        Self::default()
    }
}

/// Copy of [`core::clone::Clone`]. Upgrading and patching with a borrowed object use it,
/// because the values cannot be moved out of a reference.
#[doc(hidden)]
#[diagnostic::on_unimplemented(message = "the trait bound `{Self}: Clone` is not satisfied")]
pub trait Clone<const INDEX: usize> {
    fn __optionize_clone(&self) -> Self;
}

impl<const INDEX: usize, Value: core::clone::Clone> Clone<INDEX> for Value {
    #[inline]
    fn __optionize_clone(&self) -> Self {
        self.clone()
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
