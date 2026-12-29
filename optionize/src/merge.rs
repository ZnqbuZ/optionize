/// Combines two objects of the same subject into one.
///
/// The macro implements this trait for the object. `Subject` is a parameter of the trait so
/// that a crate can implement it for an object from another crate.
pub trait Merge<Subject>: Sized {
    /// Returns `true` if no field holds an update.
    ///
    /// A field that is `None` holds none. A nested object holds one if its own `is_empty`
    /// returns `false`. A flattened field that is not nested always counts as an update, since
    /// it always holds a value, so an object with such a field is never empty.
    fn is_empty(&self) -> bool;

    /// Merges the updates of `other` into `self`.
    ///
    /// If both have an update for the same field, the one from `other` wins. If only `self` has
    /// one, it stays. Nested objects are merged in the same way, field by field. A flattened
    /// field that is not nested always takes the value from `other`.
    fn merge(&mut self, other: Self);
}

/// For nested fields of the type `Option<Child>`.
impl<Subject, Object: Merge<Subject>> Merge<Option<Subject>> for Option<Object> {
    /// Always `false`, because both values are updates: `None` removes the subject, and `Some`
    /// creates it if there is none.
    fn is_empty(&self) -> bool {
        false
    }

    /// Merges two `Some` with each other. Otherwise, `other` replaces `self`.
    ///
    /// So if `self` is `None` and `other` is `Some`, only the patch in `other` remains.
    /// Applying one after the other would remove the subject and then create a new one, but a
    /// single `Option<Object>` cannot express that.
    fn merge(&mut self, other: Self) {
        match (self, other) {
            (Some(this), Some(other)) => this.merge(other),
            (this, other) => *this = other,
        }
    }
}

/// The copy of [`Merge`] for bounds on nested objects. [`crate::field`] explains why copies are
/// needed.
pub mod nested {
    /// Copy of [`Merge`](super::Merge).
    #[doc(hidden)]
    #[diagnostic::on_unimplemented(
        message = "the trait bound `{Self}: Merge<{Subject}>` is not satisfied"
    )]
    pub trait Merge<const INDEX: usize, Subject> {
        fn __optionize_is_empty(&self) -> bool;
        fn __optionize_merge(&mut self, other: Self);
    }

    impl<const INDEX: usize, Subject, Object> Merge<INDEX, Subject> for Object
    where
        Object: super::Merge<Subject>,
    {
        #[inline]
        fn __optionize_is_empty(&self) -> bool {
            self.is_empty()
        }

        #[inline]
        fn __optionize_merge(&mut self, other: Self) {
            self.merge(other);
        }
    }
}
