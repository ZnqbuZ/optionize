/// Merges two partial objects of the same subject.
///
/// The macro implements this trait for the optionized object, next to
/// [`Optionize`](crate::Optionize). `Subject` is a trait parameter so a crate can implement it for
/// an external object.
pub trait Merge<Subject>: Sized {
    /// Merges another optionized struct into this one.
    /// By default, `Some` values from the `other` struct will overwrite values in `self`.
    /// `None` values from the `other` struct will leave `self` unchanged.
    /// Generated nested fields merge recursively; flattened fields always participate.
    fn merge(&mut self, other: Self);
}
