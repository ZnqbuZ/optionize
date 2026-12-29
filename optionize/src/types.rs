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

/// The macro implements this for the struct that it is on. `Other` is the struct on the other
/// side of the mapping: the object if the annotated struct is the subject, and the subject if
/// it is the object.
///
/// A parent uses it for a field with `nest` but without a type, as in
/// `#[optionize(nest)] child: Child`, to find the object that belongs to `Child`. The object
/// need not be imported for this, and `Child` may be an alias.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not declare a mapping",
    label = "not a struct with `#[optionized]`",
    note = "name the nested type instead: `nest = Type`"
)]
pub trait Mapped {
    type Other;
}

impl<Value: Mapped> Mapped for Option<Value> {
    type Other = Option<Value::Other>;
}
