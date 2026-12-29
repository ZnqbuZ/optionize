use alloc::boxed::Box;
use core::error::Error;

use crate::Same;

/// Turns an object into the complete subject, if no required field is missing.
///
/// The macro implements this trait for the object unless the struct has the option `partial`.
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
/// If an object has several subjects, name one in the call, unless the type of the result is
/// already known:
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
/// patch.validate::<First>().unwrap();
/// let first: First = patch.upgrade().unwrap();
/// assert_eq!(first.value, 7);
/// let second = Patch { value: Some(9) }.upgrade::<Second>().unwrap();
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
/// #[optionize(object = Patch)]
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
/// # #[optionize(object = Patch)]
/// # struct Config<Value> {
/// #     value: u32,
/// #     #[optionize(skip)]
/// #     marker: PhantomData<Value>,
/// # }
/// let config = Patch { value: Some(7) }.upgrade::<Config<String>>().unwrap();
/// assert_eq!(config.value, 7);
/// Patch { value: Some(7) }.validate::<Config<String>>().unwrap();
/// ```
#[diagnostic::on_unimplemented(
    message = "The type `{Self}` cannot be upgraded to `{Subject}`",
    label = "lacks upgrade logic",
    note = "`{Self}` has no upgrade logic when its struct is annotated with `#[optionize(partial)]`"
)]
pub trait Upgrade<Subject>: Sized {
    /// The errors of [`validate`](Self::validate) and [`upgrade`](Self::upgrade). The macro
    /// uses [`ErrorCollection`](crate::ErrorCollection).
    ///
    /// Each error must convert into a `Box<dyn Error + Send + Sync>`, because the parent of a
    /// nested object stores it in such a box, as the source of its own error. Every type that
    /// implements [`Error`] and is `Send + Sync + 'static` does that, and so do some types that
    /// do not implement [`Error`], such as `anyhow::Error` and `String`. The collection itself
    /// may borrow.
    type UpgradeErrors: IntoIterator<Item: Into<Box<dyn Error + Send + Sync>>>;

    /// Checks that no required field is missing, neither here nor in a nested object. Returns
    /// an error for each field that is.
    ///
    /// It does not convert any values, so [`upgrade`](Self::upgrade) can still fail afterwards
    /// if a field has a fallible conversion.
    fn validate<_Subject: Same<Subject>>(&self) -> Result<(), Self::UpgradeErrors>
    where
        Subject: Same<_Subject>;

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
    fn upgrade<_Subject: Same<Subject>>(self) -> Result<Subject, Self::UpgradeErrors>
    where
        Subject: Same<_Subject>;
}

/// Turns a complete subject into an object that has an update for every field. This is the
/// opposite of [`Upgrade`].
///
/// The macro implements this trait for the subject if every field can be converted into the
/// type that the object has for it, and if every nested struct implements this trait as well.
///
/// If the subject has only one object, `subject.downgrade()` infers it. If there are several,
/// name one in the call, unless the type of the result is already known:
///
/// ```rust
/// use optionize::{optionized, Downgrade};
/// struct Config { port: u16 }
/// #[optionized]
/// #[optionize(subject = Config)]
/// struct Patch { port: Option<u16> }
/// #[optionized]
/// #[optionize(subject = Config)]
/// struct Preset { port: Option<u16> }
///
/// assert_eq!(Config { port: 80 }.downgrade::<Patch>().port, Some(80));
/// let preset: Preset = Config { port: 80 }.downgrade();
/// assert_eq!(preset.port, Some(80));
///
/// // The method can also be passed as a function:
/// let configs = [Config { port: 80 }, Config { port: 81 }];
/// let patches = configs.map(Config::downgrade::<Patch>);
/// assert_eq!(patches[1].port, Some(81));
/// ```
pub trait Downgrade<Object>: Sized {
    /// Moves the fields of the subject into an object.
    ///
    /// An ordinary field becomes `Some`, and a flattened field stays as it is. Nested structs
    /// are downgraded as well. Skipped fields are dropped.
    fn downgrade<_Object: Same<Object>>(self) -> Object
    where
        Object: Same<_Object>;
}

/// For nested fields of the type `Option<Child>`. An object that is `None` is complete, and the
/// subject becomes `None` as well.
impl<Subject, Object> Upgrade<Option<Subject>> for Option<Object>
where
    Object: Upgrade<Subject>,
{
    type UpgradeErrors = Object::UpgradeErrors;

    fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
        self.as_ref().map_or(Ok(()), Object::validate)
    }

    fn upgrade<_Subject>(self) -> Result<Option<Subject>, Self::UpgradeErrors> {
        self.map(Object::upgrade).transpose()
    }
}

/// For nested fields of the type `Option<Child>` in a borrowed object. The `&Option<Object>`
/// becomes an `Option<&Object>`, which then uses the implementation above.
impl<'o, Subject, Object> Upgrade<Option<Subject>> for &'o Option<Object>
where
    &'o Object: Upgrade<Subject>,
{
    type UpgradeErrors = <&'o Object as Upgrade<Subject>>::UpgradeErrors;

    fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
        self.as_ref().validate()
    }

    fn upgrade<_Subject>(self) -> Result<Option<Subject>, Self::UpgradeErrors> {
        self.as_ref().upgrade()
    }
}

/// For nested fields of the type `Option<Child>`.
impl<Subject: Downgrade<Object>, Object> Downgrade<Option<Object>> for Option<Subject> {
    fn downgrade<_Object>(self) -> Option<Object> {
        self.map(Subject::downgrade)
    }
}

/// The copies of [`Upgrade`] and [`Downgrade`] for bounds on nested structs. [`crate::field`]
/// explains why copies are needed.
pub mod nested {
    use alloc::boxed::Box;
    use core::error::Error;

    /// Copy of [`Upgrade`](super::Upgrade).
    #[doc(hidden)]
    pub trait Upgrade<const INDEX: usize, Subject>: Sized {
        type UpgradeErrors: IntoIterator<Item: Into<Box<dyn Error + Send + Sync>>>;
        fn __optionize_validate(&self) -> Result<(), Self::UpgradeErrors>;
        fn __optionize_upgrade(self) -> Result<Subject, Self::UpgradeErrors>;
    }

    impl<const INDEX: usize, Subject, Object> Upgrade<INDEX, Subject> for Object
    where
        Object: super::Upgrade<Subject>,
    {
        type UpgradeErrors = Object::UpgradeErrors;

        #[inline]
        fn __optionize_validate(&self) -> Result<(), Self::UpgradeErrors> {
            self.validate()
        }

        #[inline]
        fn __optionize_upgrade(self) -> Result<Subject, Self::UpgradeErrors> {
            self.upgrade()
        }
    }

    /// Copy of [`Downgrade`](super::Downgrade).
    #[doc(hidden)]
    pub trait Downgrade<const INDEX: usize, Object> {
        fn __optionize_downgrade(self) -> Object;
    }

    impl<const INDEX: usize, Object, Subject> Downgrade<INDEX, Object> for Subject
    where
        Subject: super::Downgrade<Object>,
    {
        #[inline]
        fn __optionize_downgrade(self) -> Object {
            self.downgrade()
        }
    }
}
