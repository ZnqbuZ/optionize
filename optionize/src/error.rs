use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use core::any::type_name;
use core::error::Error as _;
use core::fmt::{self, Display};
use core::ops::{Deref, DerefMut};

/// The names of a field in the subject and in the object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FieldInfo {
    pub subject: &'static str,
    pub object: &'static str,
}

impl Display for FieldInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { subject, object } = self;
        if subject == object {
            write!(f, "`{subject}`")
        } else {
            write!(f, "optionized `{object}` -> original `{subject}`")
        }
    }
}

/// The names of a subject and its object, as [`type_name`] returns them.
///
/// The exact text can change with the version of the compiler. So do not compare the names with
/// a string, but with the result of [`TypeInfo::of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TypeInfo {
    pub subject: &'static str,
    pub object: &'static str,
}

impl TypeInfo {
    /// Returns the names of these two types, for example to check which mapping an error comes
    /// from:
    ///
    /// ```rust
    /// use optionize::{optionized, TypeInfo, Upgrade};
    /// #[optionized]
    /// struct Server { port: u16 }
    ///
    /// let errors = ServerOptional { port: None }.validate().unwrap_err();
    /// assert_eq!(errors[0].ty, TypeInfo::of::<Server, ServerOptional>());
    /// ```
    pub fn of<Subject: ?Sized, Object: ?Sized>() -> Self {
        Self {
            subject: type_name::<Subject>(),
            object: type_name::<Object>(),
        }
    }
}

impl Display for TypeInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` -> `{}`", self.object, self.subject)
    }
}

/// A field that could not be upgraded or patched, and the reason.
#[derive(Debug)]
pub struct Error {
    /// The subject and the object that the field belongs to.
    pub ty: TypeInfo,
    /// The field that failed. With [`ErrorKind::Nested`], this is the field that contains the
    /// nested object. [`path`](Error::path) also returns the fields inside of that.
    pub field: FieldInfo,
    /// The reason why it failed.
    pub kind: ErrorKind,
}

/// Why the field of an [`Error`] could not be upgraded or patched.
///
/// [`Display`] only describes the reason. The error that caused it is the
/// [`source`](core::error::Error::source) of the [`Error`].
#[derive(Debug)]
pub enum ErrorKind {
    /// The object has no value for the field, and the field has no default.
    Missing,
    /// The nested object could not be upgraded or patched. This is one of its errors.
    Nested(Box<dyn core::error::Error + Send + Sync>),
    /// The value could not be converted into the type that the field has in the subject.
    Convert(Box<dyn core::error::Error + Send + Sync>),
}

impl Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "Missing required field",
            Self::Nested(_) => "Nested field failed",
            Self::Convert(_) => "Failed to convert field",
        })
    }
}

impl Error {
    /// The path to the field that failed: the fields that contain it, from the outside to the
    /// inside, and then the field itself.
    ///
    /// ```rust
    /// use optionize::{optionized, Upgrade};
    /// #[optionized]
    /// struct Tls { cert: String }
    /// #[optionized]
    /// struct Server { #[optionize(nest)] tls: Tls }
    ///
    /// let patch = ServerOptional { tls: Some(TlsOptional { cert: None }) };
    /// let errors = patch.validate().unwrap_err();
    /// assert_eq!(errors[0].path().to_string(), "tls.cert");
    /// ```
    pub const fn path(&self) -> FieldPath<'_> {
        FieldPath { next: Some(self) }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { ty, field, kind } = self;
        write!(f, "{kind} in {ty}: {field}")
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match &self.kind {
            ErrorKind::Nested(source) | ErrorKind::Convert(source) => Some(&**source),
            ErrorKind::Missing => None,
        }
    }
}

/// The path to a field that failed, as returned by [`Error::path`]. It is an iterator over the
/// fields, which begins with the outermost one.
///
/// [`Display`] writes the names of the fields in the object, joined by dots. If a nested object
/// uses another error type than [`Error`], the path ends at the field that contains this
/// object.
#[derive(Debug, Clone)]
pub struct FieldPath<'e> {
    next: Option<&'e Error>,
}

impl<'e> Iterator for FieldPath<'e> {
    type Item = &'e FieldInfo;

    fn next(&mut self) -> Option<Self::Item> {
        let error = self.next?;
        self.next = match &error.kind {
            ErrorKind::Nested(source) => source.downcast_ref(),
            ErrorKind::Missing | ErrorKind::Convert(_) => None,
        };
        Some(&error.field)
    }
}

impl Display for FieldPath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, field) in self.clone().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            f.write_str(field.object)?;
        }
        Ok(())
    }
}

/// The errors that occurred while an object was validated, upgraded, or applied to a subject.
///
/// The generated code does not stop at the first field that fails. So there is an [`Error`] for
/// each of them, and for a nested object, one for each of its errors. The collection
/// dereferences to the `Vec`, so `errors[0]`, `errors.len()`, and `errors.iter()` work.
///
/// [`Display`] groups the errors by their structs. Below each error, it writes the ones that
/// caused it.
#[derive(Debug, Default)]
pub struct ErrorCollection {
    pub errors: Vec<Error>,
}

impl Deref for ErrorCollection {
    type Target = Vec<Error>;

    fn deref(&self) -> &Self::Target {
        &self.errors
    }
}

impl DerefMut for ErrorCollection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.errors
    }
}

impl From<Vec<Error>> for ErrorCollection {
    fn from(errors: Vec<Error>) -> Self {
        Self { errors }
    }
}

impl From<ErrorCollection> for Vec<Error> {
    fn from(collection: ErrorCollection) -> Self {
        collection.errors
    }
}

impl<Target: ?Sized> AsRef<Target> for ErrorCollection
where
    Vec<Error>: AsRef<Target>,
{
    fn as_ref(&self) -> &Target {
        self.errors.as_ref()
    }
}

impl<Target: ?Sized> AsMut<Target> for ErrorCollection
where
    Vec<Error>: AsMut<Target>,
{
    fn as_mut(&mut self) -> &mut Target {
        self.errors.as_mut()
    }
}

impl IntoIterator for ErrorCollection {
    type Item = Error;
    type IntoIter = alloc::vec::IntoIter<Error>;

    fn into_iter(self) -> Self::IntoIter {
        self.errors.into_iter()
    }
}

impl<'e> IntoIterator for &'e ErrorCollection {
    type Item = &'e Error;
    type IntoIter = core::slice::Iter<'e, Error>;

    fn into_iter(self) -> Self::IntoIter {
        self.errors.iter()
    }
}

impl<'e> IntoIterator for &'e mut ErrorCollection {
    type Item = &'e mut Error;
    type IntoIter = core::slice::IterMut<'e, Error>;

    fn into_iter(self) -> Self::IntoIter {
        self.errors.iter_mut()
    }
}

impl Display for ErrorCollection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.errors.is_empty() {
            return write!(f, "No errors");
        }

        write!(f, "Failed with {} error(s):", self.errors.len())?;

        for ty in self
            .errors
            .iter()
            .map(|error| &error.ty)
            .collect::<BTreeSet<_>>()
        {
            write!(f, "\n  {}", ty)?;
            for error in self.errors.iter().filter(|error| error.ty == *ty) {
                write!(f, "\n    - {}: {}", error.kind, error.field)?;
                // The cause is the last source; nested objects add one level each.
                let mut source = error.source();
                let mut indent = 6;
                while let Some(error) = source {
                    write!(f, "\n{:indent$}- {error}", "")?;
                    source = error.source();
                    indent += 2;
                }
            }
        }

        Ok(())
    }
}

impl core::error::Error for ErrorCollection {}

impl FromIterator<Error> for ErrorCollection {
    fn from_iter<Iterable: IntoIterator<Item = Error>>(iter: Iterable) -> Self {
        Self {
            errors: iter.into_iter().collect(),
        }
    }
}

impl Extend<Error> for ErrorCollection {
    fn extend<Iterable: IntoIterator<Item = Error>>(&mut self, iter: Iterable) {
        self.errors.extend(iter);
    }
}

/// Collects the errors of the fields of one object, so that generated code can report all of them
/// and not only the first one. `Upgrade` and `TryPatch` use it.
///
/// The methods [`missing`](Self::missing), [`converted`](Self::converted), and
/// [`nested`](Self::nested) correspond to the variants of [`ErrorKind`].
#[doc(hidden)]
pub struct Failures {
    ty: TypeInfo,
    /// `None` as long as no field has failed. An empty collection means that one has failed, but
    /// without any error. A nested object that is written by hand can do that.
    errors: Option<ErrorCollection>,
}

impl Failures {
    #[inline]
    pub fn of<Subject: ?Sized, Object: ?Sized>() -> Self {
        Self {
            ty: TypeInfo::of::<Subject, Object>(),
            errors: None,
        }
    }

    fn add(&mut self, field: FieldInfo, kinds: impl IntoIterator<Item = ErrorKind>) {
        let ty = self.ty;
        self.errors
            .get_or_insert_default()
            .extend(kinds.into_iter().map(|kind| Error { ty, field, kind }));
    }

    /// Adds the error that the object has no value for `field`.
    pub fn missing(&mut self, field: FieldInfo) {
        self.add(field, [ErrorKind::Missing]);
    }

    /// Returns the value that the conversion of `field` has returned. If it has returned an
    /// error, this adds it, and returns `None`.
    pub fn converted<Value>(
        &mut self,
        field: FieldInfo,
        result: Result<Value, impl Into<Box<dyn core::error::Error + Send + Sync>>>,
    ) -> Option<Value> {
        result
            .map_err(|error| self.add(field, [ErrorKind::Convert(error.into())]))
            .ok()
    }

    /// Does the same as [`converted`](Self::converted) for the result of a nested object, which
    /// can contain several errors.
    pub fn nested<Value>(
        &mut self,
        field: FieldInfo,
        result: Result<
            Value,
            impl IntoIterator<Item: Into<Box<dyn core::error::Error + Send + Sync>>>,
        >,
    ) -> Option<Value> {
        result
            .map_err(|errors| {
                let errors = errors.into_iter().map(Into::into);
                self.add(field, errors.map(ErrorKind::Nested));
            })
            .ok()
    }

    /// Returns the errors, or `Ok` if no field has failed.
    #[inline]
    pub fn finish(self) -> Result<(), ErrorCollection> {
        self.errors.map_or(Ok(()), Err)
    }
}

/// For code that already knows that a field has failed.
impl From<Failures> for ErrorCollection {
    #[inline]
    fn from(failures: Failures) -> Self {
        failures.errors.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;

    fn missing(field: &'static str) -> Error {
        Error {
            ty: TypeInfo {
                subject: "Config",
                object: "ConfigOptional",
            },
            field: FieldInfo {
                subject: field,
                object: field,
            },
            kind: ErrorKind::Missing,
        }
    }

    #[test]
    fn error_display_includes_mapping_and_field_names() {
        let ty = TypeInfo {
            subject: "Config",
            object: "ConfigOptional",
        };
        let field = FieldInfo {
            subject: "enabled",
            object: "active",
        };
        assert_eq!(ty.to_string(), "`ConfigOptional` -> `Config`");
        assert_eq!(
            field.to_string(),
            "optionized `active` -> original `enabled`"
        );
        assert_eq!(
            missing("enabled").to_string(),
            "Missing required field in `ConfigOptional` -> `Config`: `enabled`"
        );
        assert_eq!(
            Error {
                ty,
                field,
                kind: ErrorKind::Nested(Box::new(missing("child")))
            }
            .to_string(),
            "Nested field failed in `ConfigOptional` -> `Config`: optionized `active` -> original `enabled`"
        );
    }

    #[test]
    fn convert_error_display_names_the_field_and_prints_its_source() {
        let error = Error {
            ty: TypeInfo {
                subject: "Config",
                object: "ConfigOptional",
            },
            field: FieldInfo {
                subject: "addr",
                object: "addr",
            },
            kind: ErrorKind::Convert(Box::new(missing("inner"))),
        };
        assert_eq!(
            error.to_string(),
            "Failed to convert field in `ConfigOptional` -> `Config`: `addr`"
        );
        assert!(error.source().is_some());
        let errors = ErrorCollection::from(vec![error]);
        assert_eq!(
            errors.to_string(),
            concat!(
                "Failed with 1 error(s):\n",
                "  `ConfigOptional` -> `Config`\n",
                "    - Failed to convert field: `addr`\n",
                "      - Missing required field in `ConfigOptional` -> `Config`: `inner`",
            )
        );
    }

    #[test]
    fn error_collection_display_prints_every_source_down_to_the_cause() {
        fn nested(subject: &'static str, object: &'static str, source: Error) -> Error {
            Error {
                ty: TypeInfo { subject, object },
                field: FieldInfo {
                    subject: "child",
                    object: "child",
                },
                kind: ErrorKind::Nested(Box::new(source)),
            }
        }
        let convert = Error {
            ty: TypeInfo {
                subject: "Leaf",
                object: "LeafOptional",
            },
            field: FieldInfo {
                subject: "port",
                object: "port",
            },
            kind: ErrorKind::Convert(Box::new("http".parse::<u16>().unwrap_err())),
        };
        let deep = |error| {
            nested(
                "Root",
                "RootOptional",
                nested("Node", "NodeOptional", error),
            )
        };
        let errors = ErrorCollection::from(vec![deep(missing("host")), deep(convert)]);
        assert_eq!(
            errors.to_string(),
            concat!(
                "Failed with 2 error(s):\n",
                "  `RootOptional` -> `Root`\n",
                "    - Nested field failed: `child`\n",
                "      - Nested field failed in `NodeOptional` -> `Node`: `child`\n",
                "        - Missing required field in `ConfigOptional` -> `Config`: `host`\n",
                "    - Nested field failed: `child`\n",
                "      - Nested field failed in `NodeOptional` -> `Node`: `child`\n",
                "        - Failed to convert field in `LeafOptional` -> `Leaf`: `port`\n",
                "          - invalid digit found in string",
            )
        );
    }

    #[test]
    fn error_collection_groups_display_without_reordering_stored_errors() {
        let alpha = TypeInfo {
            subject: "Alpha",
            object: "AlphaOptional",
        };
        let errors = ErrorCollection::from(vec![
            missing("last"),
            Error {
                ty: alpha,
                field: FieldInfo {
                    subject: "nested",
                    object: "child",
                },
                kind: ErrorKind::Nested(Box::new(missing("value"))),
            },
            Error {
                ty: alpha,
                field: FieldInfo {
                    subject: "name",
                    object: "name",
                },
                kind: ErrorKind::Missing,
            },
        ]);
        assert_eq!(
            errors.to_string(),
            concat!(
                "Failed with 3 error(s):\n",
                "  `AlphaOptional` -> `Alpha`\n",
                "    - Nested field failed: optionized `child` -> original `nested`\n",
                "      - Missing required field in `ConfigOptional` -> `Config`: `value`\n",
                "    - Missing required field: `name`\n",
                "  `ConfigOptional` -> `Config`\n",
                "    - Missing required field: `last`",
            )
        );
        assert!(matches!(
            errors.first(),
            Some(Error {
                field: FieldInfo {
                    subject: "last",
                    object: "last"
                },
                kind: ErrorKind::Missing,
                ..
            })
        ));
    }

    #[test]
    fn error_collection_collects_extends_and_iterates_in_insertion_order() {
        let mut errors = [missing("first"), missing("second")]
            .into_iter()
            .collect::<ErrorCollection>();
        errors.extend([missing("third")]);
        let fields = (&errors)
            .into_iter()
            .map(|error| error.field.to_string())
            .collect::<Vec<_>>();
        assert_eq!(fields, ["`first`", "`second`", "`third`"]);

        for error in &mut errors {
            error.ty.object = "RenamedOptional";
        }
        let mut errors = errors.into_iter();
        for name in ["first", "second", "third"] {
            assert!(
                matches!(errors.next(), Some(Error { ty: TypeInfo { subject: "Config", object: "RenamedOptional" }, field: FieldInfo { subject: field, .. }, kind: ErrorKind::Missing }) if field == name)
            );
        }
        assert!(errors.next().is_none());
    }

    #[test]
    fn error_collection_converts_from_into_and_borrows_as_a_vec() {
        let mut errors = ErrorCollection::from(vec![missing("first")]);
        errors.push(missing("second"));
        AsMut::<[Error]>::as_mut(&mut errors).reverse();
        assert_eq!(AsRef::<Vec<Error>>::as_ref(&errors).len(), 2);
        assert!(errors.source().is_none());
        let errors = Vec::<Error>::from(errors);
        assert_eq!(errors[0].field.to_string(), "`second`");
    }

    #[test]
    fn error_collection_display_describes_an_empty_collection() {
        let errors = ErrorCollection::default();
        assert!(errors.is_empty());
        assert_eq!(errors.to_string(), "No errors");
    }
}
