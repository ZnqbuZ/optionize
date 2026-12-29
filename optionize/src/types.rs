//! Traits that tell the generated code a type which the macro cannot find in its input. The macro
//! only sees tokens, so it does not know what an alias stands for.

/// `<Option<Value> as Optional>::Value` is `Value`.
///
/// With `subject = ...`, the user declares the fields of the object as `Option<Value>`, and the
/// macro needs the type `Value`. It cannot take that from the tokens, since the type may be an
/// alias.
#[doc(hidden)]
pub trait Optional {
    type Value;
}

impl<Value> Optional for Option<Value> {
    type Value = Value;
}
