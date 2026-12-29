use core::error::Error;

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
    /// Each error must be `Send + Sync + 'static`, because the parent of a nested object stores
    /// it as the source of its own error. The collection itself may borrow. The same applies to
    /// [`Upgrade::UpgradeErrors`](crate::Upgrade::UpgradeErrors).
    type PatchErrors: IntoIterator<Item: Error + Send + Sync + 'static>;

    /// Prepares the patch, without changing any subject.
    fn stage(self) -> Result<Self::Staged, Self::PatchErrors>;

    /// Writes the result of [`stage`](Self::stage) into the subject.
    fn apply(staged: Self::Staged, subject: &mut Subject);

    /// Patches `subject`, or returns the errors and leaves it unchanged.
    fn try_patch(self, subject: &mut Subject) -> Result<(), Self::PatchErrors> {
        Self::apply(self.stage()?, subject);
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
/// implement this trait, too.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot patch `{Subject}` infallibly",
    label = "patching this type can fail",
    note = "a conversion in `{Self}` or in one of its nested objects can fail; use `try_patch` or `try_load`"
)]
pub trait Patch<Subject> {
    /// Patches `subject`.
    fn patch(self, subject: &mut Subject);
}

/// Does the same as [`Patch`] and [`TryPatch`], but is called on the subject:
/// `subject.load(object)` instead of `object.patch(&mut subject)`.
///
/// [`Downgrade`](crate::Downgrade) goes in the opposite direction and turns a subject into an
/// object.
///
/// The macro implements this trait for every subject. Each method only requires the trait that
/// it uses, so an object that does not implement [`Patch`] still works with
/// [`try_load`](Self::try_load).
pub trait Load<Object>: Sized {
    /// Patches `self` with `object`. See [`patch`](Patch::patch).
    fn load(&mut self, object: Object)
    where
        Object: Patch<Self>,
    {
        object.patch(self);
    }

    /// Patches `self` with `object`, or returns the errors and leaves it unchanged. See
    /// [`try_patch`](TryPatch::try_patch).
    fn try_load(&mut self, object: Object) -> Result<(), <Object as TryPatch<Self>>::PatchErrors>
    where
        Object: TryPatch<Self>,
    {
        object.try_patch(self)
    }
}
