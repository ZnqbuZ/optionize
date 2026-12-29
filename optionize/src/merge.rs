/// Combines two objects of the same subject into one.
///
/// The macro implements this trait for the object. `Subject` is a parameter of the trait so
/// that a crate can implement it for an object from another crate.
pub trait Merge<Subject>: Sized {
    /// Merges the updates of `other` into `self`.
    ///
    /// If both have an update for the same field, the one from `other` wins. If only `self` has
    /// one, it stays. Nested objects are merged in the same way, field by field. A flattened
    /// field that is not nested always takes the value from `other`.
    fn merge(&mut self, other: Self);
}
