use core::error::Error;

/// Turns an object into the complete subject, if no required field is missing.
///
/// The macro implements this trait for the object unless the struct has the option `partial`
/// without `upgradable`.
///
/// `Subject` is a parameter of the trait for two reasons. A crate can implement the trait for
/// an object from another crate, such as a generated protobuf struct. And an object can have
/// several subjects, with one implementation for each. If there is only one, a call infers it.
/// Generic code names the subject in the bound:
///
/// ```rust
/// use optionize::{optionized, Upgrade};
///
/// fn upgrade<Patch, Subject>(patch: Patch) -> Result<Subject, Patch::UpgradeErrors>
/// where
///     Patch: Upgrade<Subject>,
/// {
///     patch.upgrade()
/// }
///
/// #[optionized]
/// struct Config<Value> { value: Value }
/// let config = upgrade(ConfigOptional { value: Some(String::from("node")) }).unwrap();
/// assert_eq!(config.value, "node");
/// ```
///
/// If an object has several subjects, name one as the parameter of the trait, unless the type of
/// the result is already known:
///
/// ```rust
/// use optionize::{optionized, Upgrade};
/// struct Patch { value: Option<u32> }
/// #[optionized]
/// #[optionize(object = Patch)]
/// struct First { value: u32 }
/// #[optionized]
/// #[optionize(object = Patch)]
/// struct Second { value: u32 }
///
/// let patch = Patch { value: Some(7) };
/// Upgrade::<First>::validate(&patch).unwrap();
/// let first: First = patch.upgrade().unwrap();
/// assert_eq!(first.value, 7);
/// let second = Upgrade::<Second>::upgrade(Patch { value: Some(9) }).unwrap();
/// assert_eq!(second.value, 9);
/// ```
///
/// `validate` does not return the subject, so with several subjects, it does not compile
/// without the name of one:
///
/// ```compile_fail,E0284
/// # use optionize::{optionized, Upgrade};
/// # struct Patch { value: Option<u32> }
/// # #[optionized]
/// # #[optionize(object = Patch)]
/// # struct First { value: u32 }
/// # #[optionized]
/// # #[optionize(object = Patch)]
/// # struct Second { value: u32 }
/// Patch { value: Some(1) }.validate().unwrap();
/// ```
///
/// The same applies to `upgrade` if nothing determines the type of the result:
///
/// ```compile_fail,E0284
/// # use optionize::{optionized, Upgrade};
/// # struct Patch { value: Option<u32> }
/// # #[optionized]
/// # #[optionize(object = Patch)]
/// # struct First { value: u32 }
/// # #[optionized]
/// # #[optionize(object = Patch)]
/// # struct Second { value: u32 }
/// let _ = Patch { value: Some(1) }.upgrade().unwrap();
/// ```
///
/// Even an object with a single subject needs this if the subject has a type parameter that the
/// object lacks. Here, only `Config<Value>` has the parameter `Value`:
///
/// ```compile_fail,E0282
/// use core::marker::PhantomData;
/// use optionize::{optionized, Upgrade};
/// struct Patch { value: Option<u32> }
/// #[optionized]
/// #[optionize(object = Patch, partial(upgradable))]
/// struct Config<Value> {
///     value: u32,
///     #[optionize(skip)]
///     marker: PhantomData<Value>,
/// }
/// let _ = Patch { value: Some(1) }.upgrade().unwrap();
/// ```
///
/// Name the subject with its type argument:
///
/// ```rust
/// # use core::marker::PhantomData;
/// # use optionize::{optionized, Upgrade};
/// # struct Patch { value: Option<u32> }
/// # #[optionized]
/// # #[optionize(object = Patch, partial(upgradable))]
/// # struct Config<Value> {
/// #     value: u32,
/// #     #[optionize(skip)]
/// #     marker: PhantomData<Value>,
/// # }
/// let config: Config<String> = Patch { value: Some(7) }.upgrade().unwrap();
/// assert_eq!(config.value, 7);
/// Upgrade::<Config<String>>::validate(&Patch { value: Some(7) }).unwrap();
/// ```
#[diagnostic::on_unimplemented(
    message = "The type `{Self}` cannot be upgraded to `{Subject}`",
    label = "lacks upgrade logic",
    note = "Ensure the subject of `{Self}` is not annotated partial, or is annotated with `#[optionize(partial(upgradable))]`"
)]
pub trait Upgrade<Subject>: Sized {
    /// The errors of [`validate`](Self::validate) and [`upgrade`](Self::upgrade). The macro
    /// uses [`ErrorCollection`](crate::ErrorCollection).
    ///
    /// Each error must be `Send + Sync + 'static`, because the parent of a nested object stores
    /// it as the source of its own error. The collection itself may borrow.
    type UpgradeErrors: IntoIterator<Item: Error + Send + Sync + 'static>;

    /// Checks that no required field is missing, neither here nor in a nested object. Returns
    /// an error for each field that is.
    ///
    /// It does not convert any values, so [`upgrade`](Self::upgrade) can still fail afterwards
    /// if a field has a fallible conversion.
    fn validate(&self) -> Result<(), Self::UpgradeErrors>;

    /// Turns the object into the subject, or returns the errors.
    ///
    /// It first calls [`validate`](Self::validate), and then fills the missing fields with
    /// their defaults and converts the others. The object is consumed even if this fails. Call
    /// `validate` first if you want to keep an incomplete object and correct it.
    ///
    /// The implementations of the macro compute all defaults before they move any field. A
    /// default function gets a reference to the object, and may change a nested object that
    /// contains a `Cell` or the like. If the nested object is then no longer complete, this is
    /// reported as an error of its field.
    fn upgrade(self) -> Result<Subject, Self::UpgradeErrors>;
}

/// Turns a complete subject into an object that has an update for every field. This is the
/// opposite of [`Upgrade`].
///
/// The macro implements this trait for the object if every field can be converted into the type
/// that the object has for it, and if every nested object implements this trait as well. The
/// subject does not implement it, but has the method [`downgrade`](Downgrade::downgrade):
///
/// ```compile_fail,E0277
/// use optionize::{optionized, Optionize};
/// #[optionized]
/// struct Config { enabled: bool }
/// fn accept_partial<Patch: Optionize<Config>>(_: Patch) {}
/// accept_partial(ConfigOptional { enabled: Some(true) });
/// accept_partial(Config { enabled: true });
/// ```
pub trait Optionize<Subject>: Sized {
    /// Moves the fields of the subject into an object.
    ///
    /// An ordinary field becomes `Some`, and a flattened field stays as it is. Nested structs
    /// are turned into their objects as well. Skipped fields are dropped.
    fn optionize(subject: Subject) -> Self;
}

/// Does the same as [`Optionize`], but is called on the subject: `subject.downgrade()` instead
/// of `Object::optionize(subject)`.
///
/// The macro implements this trait for every subject. If the subject has only one object,
/// `subject.downgrade()` infers it.
pub trait Downgrade<Object>: Sized {
    /// Turns `self` into an object. See [`optionize`](Optionize::optionize).
    fn downgrade(self) -> Object
    where
        Object: Optionize<Self>,
    {
        Object::optionize(self)
    }
}
