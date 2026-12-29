use alloc::boxed::Box;
use core::error::Error;

use crate::Upgrade;
use crate::bounds::Is;

/// Patches a subject in two steps, so that a patch that fails leaves the subject unchanged.
///
/// The first step, [`stage`](Self::stage), does everything that can fail, but does not write
/// anything. The second step, [`apply`](Self::apply), writes the result into the subject and
/// cannot fail. An object stages its nested objects in its own first step. So if any of them
/// fails, the whole subject stays unchanged.
///
/// The macro implements this trait for every object, with
/// [`ErrorCollection`](crate::ErrorCollection) as the error type, even if patching with the
/// object never fails. In that case, the object also implements [`Patch`].
pub trait TryPatch<Subject>: Sized {
    /// What [`stage`](Self::stage) returns for [`apply`](Self::apply) to write.
    type Staged;

    /// The errors of [`stage`](Self::stage).
    ///
    /// Each error must convert into a `Box<dyn Error + Send + Sync>`, because the parent of a
    /// nested object stores it in such a box, as the source of its own error. Every type that
    /// implements [`Error`] and is `Send + Sync + 'static` does that, and so do some types that
    /// do not implement [`Error`], such as `anyhow::Error` and `String`. The collection itself
    /// may borrow. The same applies to [`Upgrade::UpgradeErrors`].
    type PatchErrors: IntoIterator<Item: Into<Box<dyn Error + Send + Sync>>>;

    /// Prepares the patch for `subject`, without changing it.
    ///
    /// Whether this fails can depend on the subject: if an optional nested struct is `None`,
    /// the patch has to create it, which is only possible with a complete object.
    fn stage(self, subject: &Subject) -> Result<Self::Staged, Self::PatchErrors>;

    /// Writes the result of [`stage`](Self::stage) into the subject.
    ///
    /// `subject` should be the one that was passed to `stage`, as
    /// [`try_patch`](Self::try_patch) does. This is not checked, and `apply` does what `stage`
    /// has decided for the other subject. This only makes a difference for optional nested
    /// structs. If `stage` has decided to patch one, and it is `None` in this subject, it stays
    /// `None`. If `stage` has created a new one, it replaces the one in this subject.
    fn apply(staged: Self::Staged, subject: &mut Subject);

    /// Patches `subject`, or returns the errors and leaves it unchanged.
    fn try_patch(self, subject: &mut Subject) -> Result<(), Self::PatchErrors> {
        Self::apply(self.stage(subject)?, subject);
        Ok(())
    }
}

/// Patches a subject, which cannot fail.
///
/// A field of the object that is `Some` overwrites the field of the subject, and a field that
/// is `None` leaves it unchanged. Nested objects patch the nested structs in the same way. A
/// flattened field that is not nested always overwrites, and a skipped field never does.
///
/// The macro implements this trait for an object if patching with it cannot fail. That is the
/// case if none of its fields has a fallible conversion, and if all of its nested objects
/// implement this trait, too. An object that nests an optional struct does not implement it,
/// because creating that struct can fail.
///
/// If you write an object by hand, and patching with it never fails, implement this trait in
/// addition to [`TryPatch`]. [`patch`](Self::patch) must have the same effect as
/// [`try_patch`](TryPatch::try_patch), but it has no way to return an error:
///
/// ```rust
/// use optionize::{ErrorCollection, Patch, TryPatch};
///
/// struct Port(u16);
/// struct PortPatch(Option<u16>);
///
/// impl TryPatch<Port> for PortPatch {
///     type Staged = Self;
///     type PatchErrors = ErrorCollection;
///
///     fn stage(self, _: &Port) -> Result<Self, ErrorCollection> {
///         Ok(self)
///     }
///
///     fn apply(staged: Self, subject: &mut Port) {
///         if let Some(port) = staged.0 {
///             subject.0 = port;
///         }
///     }
/// }
///
/// impl Patch<Port> for PortPatch {
///     fn patch(self, subject: &mut Port) {
///         Self::apply(self, subject);
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot patch `{Subject}` infallibly",
    label = "patching this type can fail",
    note = "a conversion can fail, or an optional nested struct may have to be created, in `{Self}` or in one of its nested objects; use `try_patch` or `try_load`"
)]
pub trait Patch<Subject>: TryPatch<Subject> {
    /// Patches `subject`.
    fn patch(self, subject: &mut Subject);
}

// A type with `Patch` does not get `TryPatch` automatically. An implementation for all such
// types would conflict with the generated code (E0119): the macro cannot see whether a nested
// object implements `Patch`, so it has to generate both traits for the parent.

/// Does the same as [`TryPatch`], but is called on the subject: `subject.try_load(object)`
/// instead of `object.try_patch(&mut subject)`.
///
/// [`Downgrade`](crate::Downgrade) goes in the opposite direction and turns a subject into an
/// object.
///
/// The macro implements this trait for every subject. If you implement [`TryPatch`] yourself,
/// add an empty implementation of this trait for the subject. There is no implementation for
/// all types at once, because each implementation tells the compiler which objects a subject
/// has. If there is only one, a call infers it:
///
/// ```rust
/// use optionize::{optionized, TryLoad};
///
/// #[optionized]
/// #[optionize(attrs(derive(serde::Deserialize)))]
/// struct Config { port: u16 }
///
/// let mut config = Config { port: 80 };
/// // `from_str` can return any type. The compiler infers that it is `ConfigOptional` here.
/// config.try_load(serde_json::from_str(r#"{ "port": 8080 }"#).unwrap()).unwrap();
/// assert_eq!(config.port, 8080);
/// ```
pub trait TryLoad<Object>:
    Is<Object, Type = Object> + Is<Object, Type: TryPatch<Self>> + Sized
{
    /// Patches `self` with `object`, or returns the errors and leaves it unchanged. See
    /// [`try_patch`](TryPatch::try_patch).
    fn try_load(&mut self, object: Object) -> Result<(), <Object as TryPatch<Self>>::PatchErrors> {
        object.try_patch(self)
    }
}

/// Does the same as [`Patch`], but is called on the subject: `subject.load(object)` instead of
/// `object.patch(&mut subject)`.
///
/// It is implemented for every subject with [`TryLoad`] whose object implements [`Patch`].
pub trait Load<Object>: TryLoad<Object> + Is<Object, Type: Patch<Self>> {
    /// Patches `self` with `object`. See [`patch`](Patch::patch).
    fn load(&mut self, object: Object) {
        object.patch(self);
    }
}

impl<Subject: TryLoad<Object>, Object: Patch<Subject>> Load<Object> for Subject {}

/// The result of [`TryPatch::stage`] for an optional subject. It tells [`TryPatch::apply`] what
/// to do.
#[doc(hidden)]
pub enum StagedOption<Staged, Subject> {
    /// Set the subject to `None`.
    Clear,
    /// Patch the subject, which is `Some`.
    Patch(Staged),
    /// Set the subject to `Some` with this value.
    Create(Subject),
}

/// For nested fields of the type `Option<Child>`.
///
/// - `None` sets the subject to `None`.
/// - `Some(object)` patches the subject if it is `Some`.
/// - If the subject is `None`, `Some(object)` creates it by upgrading the object. This fails if
///   the object is not complete.
impl<Subject, Object> TryPatch<Option<Subject>> for Option<Object>
where
    Object: TryPatch<Subject, PatchErrors: From<<Object as Upgrade<Subject>>::UpgradeErrors>>
        + Upgrade<Subject>,
{
    type Staged = StagedOption<Object::Staged, Subject>;
    type PatchErrors = Object::PatchErrors;

    fn stage(self, subject: &Option<Subject>) -> Result<Self::Staged, Self::PatchErrors> {
        Ok(match (self, subject) {
            (None, _) => StagedOption::Clear,
            (Some(object), Some(subject)) => StagedOption::Patch(object.stage(subject)?),
            (Some(object), None) => StagedOption::Create(object.upgrade()?),
        })
    }

    fn apply(staged: Self::Staged, subject: &mut Option<Subject>) {
        match (staged, subject) {
            (StagedOption::Clear, subject) => *subject = None,
            (StagedOption::Create(value), subject) => *subject = Some(value),
            (StagedOption::Patch(staged), Some(subject)) => Object::apply(staged, subject),
            // `stage` has seen a subject that is `Some`, but this one is `None`, so the caller
            // has passed two different subjects. There is nothing to patch.
            (StagedOption::Patch(_), None) => {}
        }
    }
}

/// For nested fields of the type `Option<Child>` in a borrowed object. The `&Option<Object>`
/// becomes an `Option<&Object>`, which then uses the implementation above.
impl<'o, Subject, Object> TryPatch<Option<Subject>> for &'o Option<Object>
where
    &'o Object: TryPatch<Subject, PatchErrors: From<<&'o Object as Upgrade<Subject>>::UpgradeErrors>>
        + Upgrade<Subject>,
{
    type Staged = <Option<&'o Object> as TryPatch<Option<Subject>>>::Staged;
    type PatchErrors = <&'o Object as TryPatch<Subject>>::PatchErrors;

    fn stage(self, subject: &Option<Subject>) -> Result<Self::Staged, Self::PatchErrors> {
        self.as_ref().stage(subject)
    }

    fn apply(staged: Self::Staged, subject: &mut Option<Subject>) {
        <Option<&'o Object> as TryPatch<Option<Subject>>>::apply(staged, subject);
    }
}

/// For calls of `try_load` on an `Option<Subject>`. Nested fields only need [`TryPatch`].
impl<Subject, Object> TryLoad<Option<Object>> for Option<Subject>
where
    Subject: TryLoad<Object>,
    Option<Object>: TryPatch<Option<Subject>>,
{
}

// The same for a borrowed object. This requires that `&Option<Object>` implements
// `TryPatch<Option<Subject>>`.
//
// [`Is`] turns that into a bound on `Subject`. Otherwise, the compiler fails with an endless
// recursion (E0275) if `try_load` is called on a subject whose type is not known yet, as in
// `let mut subject = None;`. It then checks whether `&Option<_>` implements
// `TryPatch<Option<_>>`. The implementation for `&Option<Object>` above fits, but only if
// `&Object` implements `TryPatch` as well. As `Object` is not known, the compiler tries
// `Option<_>` for it, and starts again.
//
// If the bound is on `Subject`, the unknown type is the one that has to implement the trait. In
// that case, the compiler does not guess and waits until it knows the type.
impl<'o, Subject, Object> TryLoad<&'o Option<Object>> for Option<Subject> where
    Subject: TryLoad<&'o Object>
        + Is<&'o Option<Object>, Type = &'o Option<Object>>
        + Is<&'o Option<Object>, Type: TryPatch<Option<Subject>>>
{
}

/// The copies of [`TryPatch`] and [`Patch`] for bounds on nested objects. [`crate::field`]
/// explains why copies are needed.
pub mod nested {
    use alloc::boxed::Box;
    use core::error::Error;

    /// Copy of [`TryPatch`](super::TryPatch).
    #[doc(hidden)]
    pub trait TryPatch<const INDEX: usize, Subject>: Sized {
        type Staged;
        type PatchErrors: IntoIterator<Item: Into<Box<dyn Error + Send + Sync>>>;
        fn __optionize_stage(self, subject: &Subject) -> Result<Self::Staged, Self::PatchErrors>;
        fn __optionize_apply(staged: Self::Staged, subject: &mut Subject);
    }

    impl<const INDEX: usize, Subject, Object> TryPatch<INDEX, Subject> for Object
    where
        Object: super::TryPatch<Subject>,
    {
        type Staged = Object::Staged;
        type PatchErrors = Object::PatchErrors;

        #[inline]
        fn __optionize_stage(self, subject: &Subject) -> Result<Self::Staged, Self::PatchErrors> {
            self.stage(subject)
        }

        #[inline]
        fn __optionize_apply(staged: Self::Staged, subject: &mut Subject) {
            Self::apply(staged, subject);
        }
    }

    /// Copy of [`Patch`](super::Patch). It has no functions, because generated code only uses
    /// it in bounds.
    #[doc(hidden)]
    pub trait Patch<const INDEX: usize, Subject> {}

    impl<const INDEX: usize, Subject, Object> Patch<INDEX, Subject> for Object where
        Object: super::Patch<Subject>
    {
    }
}
