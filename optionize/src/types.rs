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

/// The macro implements this for a subject if it generates the object. `Object` is this object.
///
/// A parent uses it for a field with `nest` but without a type, as in
/// `#[optionize(nest)] child: Child`, to find the object that belongs to `Child`. The object
/// need not be imported for this, and `Child` may be an alias.
///
/// If the user has declared the object, the macro implements neither this trait nor [`Object`].
/// One of the two structs may be public and the other one private, and the compiler does not allow
/// a private type as the associated type then. A generated object always has the visibility of its
/// subject.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the object of `{Self}` is unknown",
    label = "`#[optionized]` has not generated one",
    note = "name the object instead: `nest = Type`"
)]
pub trait Subject {
    type Object;
}

impl<Value: Subject> Subject for Option<Value> {
    type Object = Option<Value::Object>;
}

/// The opposite of [`Subject`]: the macro implements this for an object that it generates.
/// `Subject` is the subject of this object.
///
/// If a parent has `subject = ...`, its fields contain the objects of the nested structs, as in
/// `#[optionize(nest)] child: Option<ChildOptional>`. It then uses this trait to find the subject
/// that belongs to `ChildOptional`.
///
/// These are two traits because a struct can be a subject and an object at the same time. With
/// `attrs(optionized)`, for example, the macro is also on the generated `ConfigOptional`. That is
/// then the object of `Config`, and the subject of `ConfigOptionalOptional`.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the subject of `{Self}` is unknown",
    label = "`#[optionized]` has not generated this object",
    note = "name the subject instead: `nest = Type`"
)]
pub trait Object {
    type Subject;
}

impl<Value: Object> Object for Option<Value> {
    type Subject = Option<Value::Subject>;
}
