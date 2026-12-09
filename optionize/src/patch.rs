/// Patches a subject in two phases, so a failed patch leaves it untouched.
///
/// [`stage`](Self::stage) does everything that can fail and keeps the result in
/// [`Staged`](Self::Staged); [`apply`](Self::apply) then writes it and cannot fail.
/// A nested object stages before any sibling is applied, which keeps the subject
/// unchanged on failure, children included. The macro implements this trait for
/// every generated object, with [`ErrorCollection`](crate::ErrorCollection) errors; whether an object can
/// fail is expressed by [`Patch`], not by these errors.
///
/// Use [`Patch`] for objects that cannot fail.
pub trait TryPatch<Subject>: Sized {
    /// The validated patch, ready to apply.
    type Staged;

    /// The failures of [`stage`](Self::stage). Like [`Upgrade::UpgradeErrors`](crate::Upgrade::UpgradeErrors),
    /// the collection may borrow, but its errors must be `Send + Sync + 'static` so
    /// a parent can store them as sources.
    type PatchErrors: IntoIterator<Item: core::error::Error + Send + Sync + 'static>;

    /// Prepares the patch without touching any subject.
    fn stage(self) -> Result<Self::Staged, Self::PatchErrors>;

    /// Writes a staged patch into the subject.
    fn apply(staged: Self::Staged, subject: &mut Subject);

    /// Stages the patch and applies it, leaving the subject unchanged on failure.
    fn try_patch(self, subject: &mut Subject) -> Result<(), Self::PatchErrors> {
        Self::apply(self.stage()?, subject);
        Ok(())
    }
}

/// Patches a subject with the values of an optionized struct.
/// If a field is `Some`, it will overwrite the subject's corresponding field.
/// If it is `None`, the subject's field remains unchanged. Generated nested
/// fields patch recursively; flattened fields always participate, and skipped
/// subject fields remain unchanged.
///
/// Generated objects implement it unless one of their conversions can fail, and
/// require it from every nested object, so it is inferred through the tree.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot patch `{Subject}` infallibly",
    label = "patching this type can fail",
    note = "a conversion in `{Self}` or in one of its nested objects can fail; use `try_patch` or `try_load`"
)]
pub trait Patch<Subject> {
    /// Applies the patch to the subject.
    fn patch(self, subject: &mut Subject);
}

/// Provides loading extension methods on the original subject struct, for the
/// objects that can patch it. The object type is usually inferred from the
/// supplied patch. Each method requires only the trait it uses, so an object that
/// cannot patch infallibly can still [`try_load`](Self::try_load).
///
/// The macro implements this trait for every `(Subject, Object)` pair; see
/// [`Downgrade`](crate::Downgrade) for the opposite direction.
pub trait Load<Object>: Sized {
    /// Loads values from the provided partial struct into `self`.
    /// Delegates to [`Patch::patch`], including nested and flattened field behavior.
    fn load(&mut self, object: Object)
    where
        Object: Patch<Self>,
    {
        object.patch(self);
    }

    /// Loads values like [`load`](Self::load), leaving `self` unchanged on failure.
    /// Delegates to [`TryPatch::try_patch`].
    fn try_load(&mut self, object: Object) -> Result<(), <Object as TryPatch<Self>>::PatchErrors>
    where
        Object: TryPatch<Self>,
    {
        object.try_patch(self)
    }
}
