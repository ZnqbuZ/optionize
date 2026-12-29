//! Traits that tell the generated code a type which the macro cannot find in its input. The macro
//! only sees tokens, so it does not know what an alias stands for, or what another struct
//! declares.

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

/// The macro implements this for a struct that it is on, if this struct is the subject. `Object`
/// is the object of the mapping.
///
/// A parent uses it for a field with `nest` but without a type, as in
/// `#[optionize(nest)] child: Child`, to find the object that belongs to `Child`. The object
/// need not be imported for this, and `Child` may be an alias.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the object of `{Self}` is unknown",
    label = "`{Self}` does not declare one with `#[optionized]`",
    note = "name the object instead: `nest = Type`"
)]
pub trait Subject {
    type Object;
}

impl<Value: Subject> Subject for Option<Value> {
    type Object = Option<Value::Object>;
}
