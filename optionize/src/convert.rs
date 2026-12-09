/// Relates a partial object to its complete subject by extracting data from it.
/// Consumes a full subject and converts it into the partial object; the reverse
/// directions are [`Patch`](crate::Patch) and [`TryPatch`](crate::TryPatch) (applying) and [`Upgrade`]
/// (completing), so an object may patch fallibly.
///
/// The macro implements this trait for the optionized object. Complete subjects
/// expose borrowed baselines through [`Schema`](crate::Schema) and receive [`Downgrade`]
/// extension methods. They do not implement this trait themselves:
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
    /// Consumes the subject and converts it into its optionized version.
    /// Generated implementations populate managed fields, recursively optionizing
    /// nested fields. Flattened fields keep their unwrapped form; skipped fields
    /// are discarded.
    fn optionize(subject: Subject) -> Self;
}

/// Provides the `downgrade` extension method on the original subject struct to
/// convert it into its [`Optionize`] counterpart. The object type is usually
/// inferred from the expected return type or the later use of the patch.
///
/// The macro implements this trait for every `(Subject, Object)` pair rather than
/// blanket-implementing it, so `subject.downgrade()` infers its single object.
pub trait Downgrade<Object>: Sized {
    /// Converts `self` into its partial/optionized version.
    /// Delegates to [`Optionize::optionize`], populating managed fields.
    /// Skipped subject fields are discarded.
    fn downgrade(self) -> Object
    where
        Object: Optionize<Self>,
    {
        Object::optionize(self)
    }
}

/// Validates a partial object's completeness and upgrades it to the full subject.
///
/// The macro implements this trait by default. `partial` disables it;
/// `partial(upgradable)` restores it while allowing skipped fields.
///
/// `Subject` is a trait parameter so a crate can implement this trait for an
/// external object (e.g. generated protobuf) when the subject is local. There is
/// one implementation per `(Self, Subject)` combination, allowing several
/// subjects per object. Calls infer the subject when the complete type is uniquely
/// determined. A generic helper names the subject in its bound and can use the
/// corresponding associated error type:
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
/// If an object has several subjects, select one through the result type for
/// `upgrade()`, or use `Upgrade::<Subject>::validate(&object)` for validation:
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
/// An unconstrained validation call cannot select between those subjects:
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
/// Neither can an upgrade whose result has no known type:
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
/// Even one generic implementation needs type information if a subject parameter
/// cannot be determined from the object. Here `Value` exists only on `Config<Value>`:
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
/// Provide the missing argument through `Config<Value>` or the trait parameter:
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
    label = "Nested type lacks upgrade logic",
    note = "Ensure the subject of `{Self}` is not annotated partial, or is annotated with `#[optionize(partial(upgradable))]`"
)]
pub trait Upgrade<Subject>: Sized {
    /// Validation and upgrade failures; generated implementations use [`ErrorCollection`](crate::ErrorCollection).
    /// Custom collections may carry non-static borrows. Their yielded errors must
    /// be `Send + Sync + 'static` so nested upgrades can store them as sources.
    type UpgradeErrors: IntoIterator<Item: core::error::Error + Send + Sync + 'static>;

    /// Validates that all fields inside the optionized struct that are required for upgrading
    /// contain a value (i.e. are `Some`). It only checks completeness, recursively,
    /// and never converts a value.
    /// Returns a collection of errors if any fields are missing or if nested validations fail.
    fn validate(&self) -> Result<(), Self::UpgradeErrors>;

    /// Validates and upgrades the optionized struct into the full subject struct.
    /// Returns `Ok(Subject)` if all required fields are present, otherwise returns
    /// `Err(Self::UpgradeErrors)`. Generated implementations prepare defaults before
    /// moving fields and report a nested object that fails here as an error, since
    /// callbacks can affect shared interior state.
    /// Consumes the object in either case; call [`Self::validate`] first to keep an
    /// invalid patch available for correction.
    fn upgrade(self) -> Result<Subject, Self::UpgradeErrors>;
}
