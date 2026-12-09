use optionize::{Error, Merge, Optionize, Patch, Schema, TryPatch, Upgrade, optionized};

struct Object<'o>(&'o str);

#[derive(Debug)]
struct Errors<'e>(&'e str);

impl IntoIterator for Errors<'_> {
    type Item = std::io::Error;
    type IntoIter = std::iter::Once<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(std::io::Error::other(self.0.to_owned()))
    }
}

impl<'s> Optionize<&'s str> for Object<'s> {
    fn optionize(subject: &'s str) -> Self {
        Self(subject)
    }
}

impl<'s> Merge<&'s str> for Object<'s> {
    fn merge(&mut self, other: Self) {
        *self = other;
    }
}

impl<'s> TryPatch<&'s str> for Object<'s> {
    type Staged = Self;
    type PatchErrors = optionize::ErrorCollection;

    fn stage(self) -> Result<Self, optionize::ErrorCollection> {
        Ok(self)
    }

    fn apply(staged: Self, subject: &mut &'s str) {
        staged.patch(subject);
    }
}

impl<'s> Patch<&'s str> for Object<'s> {
    fn patch(self, subject: &mut &'s str) {
        *subject = self.0;
    }
}

impl<'s> Schema<&'s str> for Object<'s> {
    type View<'v>
        = &'s str
    where
        Self: 'v;

    fn view<'o>(&'o self) -> Self::View<'o>
    where
        &'s str: 'o,
    {
        self.0
    }
}

impl<'s> Upgrade<&'s str> for Object<'s> {
    type UpgradeErrors = Errors<'s>;

    fn validate(&self) -> Result<(), Self::UpgradeErrors> {
        if self.0.starts_with('!') {
            Err(Errors(self.0))
        } else {
            Ok(())
        }
    }

    fn upgrade(self) -> Result<&'s str, Self::UpgradeErrors> {
        self.validate()?;
        // Passes validation but cannot be built, like a value a default changed.
        if self.0.starts_with('?') {
            return Err(Errors(self.0));
        }
        Ok(self.0)
    }
}

#[optionized]
struct Parent<'p> {
    #[optionize(nest = "Object<'p>")]
    wrapped: &'p str,
    #[optionize(flatten, nest = "Object<'p>")]
    flattened: &'p str,
}

#[test]
fn nested_errors_outlive_the_borrowed_collection() {
    let errors = {
        let input = String::from("!invalid");
        let object = ParentOptional {
            wrapped: Some(Object(&input)),
            flattened: Object(&input),
        };
        object.validate().unwrap_err()
    };
    assert_eq!(errors.len(), 2);
    for error in errors {
        let Error::Nested { source, .. } = error else {
            panic!("expected a nested validation error");
        };
        assert_eq!(source.to_string(), "!invalid");
    }
}

#[test]
fn nested_upgrade_accepts_objects_with_borrowed_error_collections() {
    let input = String::from("valid");
    let object = ParentOptional {
        wrapped: Some(Object(&input)),
        flattened: Object(&input),
    };
    let subject = object.upgrade().unwrap();
    assert_eq!(subject.wrapped, input);
    assert_eq!(subject.flattened, input);
}

#[test]
fn nested_upgrade_failures_are_errors_not_panics() {
    let input = String::from("?unbuildable");
    let object = ParentOptional {
        wrapped: Some(Object(&input)),
        flattened: Object(&input),
    };
    // Validation only checks completeness, so it passes.
    object.validate().unwrap();

    let errors = object.upgrade().err().unwrap();
    // Every failing field is reported, not only the first.
    assert_eq!(errors.len(), 2);
    let fields = errors
        .iter()
        .map(|error| {
            let Error::Nested { field, source, .. } = error else {
                panic!("expected a nested error");
            };
            assert_eq!(source.to_string(), "?unbuildable");
            field.to_string()
        })
        .collect::<Vec<_>>();
    assert_eq!(fields, ["`wrapped`", "`flattened`"]);
    assert!(errors.to_string().starts_with("Failed with 2 error(s):"));
}

#[test]
fn nested_upgrade_failures_are_reported_with_missing_siblings() {
    #[optionized]
    struct Mixed<'p> {
        #[optionize(nest = "Object<'p>")]
        wrapped: &'p str,
        count: u32,
    }

    let input = String::from("?unbuildable");
    let errors = MixedOptional {
        wrapped: Some(Object(&input)),
        count: None,
    }
    .upgrade()
    .err()
    .unwrap();
    // The missing field fails validation before any child is upgraded.
    assert_eq!(errors.len(), 1);
    assert!(matches!(errors[0], Error::Missing { .. }));
}
