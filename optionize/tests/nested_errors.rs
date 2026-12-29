use optionize::{
    Downgrade, Error, ErrorKind, Merge, Patch, TryLoad, TryPatch, Upgrade, optionized,
};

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

impl<'s> Downgrade<Object<'s>> for &'s str {
    fn downgrade<_Object>(self) -> Object<'s> {
        Object(self)
    }
}

impl<'s> Merge<&'s str> for Object<'s> {
    fn is_empty(&self) -> bool {
        false
    }

    fn merge(&mut self, other: Self) {
        *self = other;
    }
}

impl<'s> TryPatch<&'s str> for Object<'s> {
    type Staged = Self;
    type PatchErrors = optionize::ErrorCollection;

    fn stage(self, _: &&'s str) -> Result<Self, optionize::ErrorCollection> {
        Ok(self)
    }

    fn apply(staged: Self, subject: &mut &'s str) {
        *subject = staged.0;
    }
}

impl<'s> Patch<&'s str> for Object<'s> {
    fn patch(self, subject: &mut &'s str) {
        Self::apply(self, subject);
    }
}

impl<'s> Upgrade<&'s str> for Object<'s> {
    type UpgradeErrors = Errors<'s>;

    fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
        if self.0.starts_with('!') {
            Err(Errors(self.0))
        } else {
            Ok(())
        }
    }

    fn upgrade<_Subject>(self) -> Result<&'s str, Self::UpgradeErrors> {
        self.validate()?;
        // An error that `validate` does not find. In practice, this happens if a default
        // function changes a nested object after it has been validated.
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
        let ErrorKind::Nested(source) = &error.kind else {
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
    // No field is missing, and `validate` does not check anything else, so it succeeds.
    object.validate().unwrap();

    let errors = object.upgrade().err().unwrap();
    // All fields that fail are reported, not only the first one.
    assert_eq!(errors.len(), 2);
    let fields = errors
        .iter()
        .map(|error| {
            let Error {
                field,
                kind: ErrorKind::Nested(source),
                ..
            } = error
            else {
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
fn paths_lead_through_renamed_fields_to_the_cause() {
    #[optionized]
    struct Leaf {
        #[optionize(name = "{}_text", as = String, with(try_from = |raw: String| raw.parse::<u16>()))]
        port: u16,
        host: String,
    }

    #[optionized]
    struct Branch<'p>(
        #[optionize(nest)] Option<Leaf>,
        #[optionize(nest = "Object<'p>")] &'p str,
    );

    #[optionized]
    struct Root<'p> {
        #[optionize(name = "child", nest)]
        branch: Branch<'p>,
    }

    let root = |port: &str, host: Option<&str>, text| RootOptional {
        child: Some(BranchOptional(
            Some(Some(LeafOptional {
                port_text: Some(port.into()),
                host: host.map(Into::into),
            })),
            Some(Object(text)),
        )),
    };
    let paths = |errors: optionize::ErrorCollection| {
        let paths = errors.iter().map(|error| error.path().to_string());
        paths.collect::<Vec<_>>()
    };
    let missing = root("x", None, "").upgrade().err().unwrap();
    assert_eq!(paths(missing), ["child.0.host"]);

    let failed = root("x", Some(""), "?").upgrade().err().unwrap();
    // The path also contains the names of the fields in the subject.
    let subject = failed[0].path().map(|field| field.subject);
    assert_eq!(subject.collect::<Vec<_>>(), ["branch", "0", "port"]);
    // If a nested object uses its own error type, the path ends at the field that contains this
    // object.
    assert_eq!(paths(failed), ["child.0.port_text", "child.1"]);
}

/// An object with errors that do not implement `Error`, but convert into a `Box<dyn Error>`.
#[derive(Debug, PartialEq)]
struct Digits(&'static str);

impl Digits {
    fn parse(self) -> Result<u32, Option<anyhow::Error>> {
        self.0
            .parse::<u32>()
            .map_err(|error| Some(anyhow::Error::from(error).context("not a number")))
    }
}

impl Downgrade<Digits> for u32 {
    fn downgrade<_Object>(self) -> Digits {
        Digits("")
    }
}

impl Merge<u32> for Digits {
    fn is_empty(&self) -> bool {
        false
    }

    fn merge(&mut self, other: Self) {
        *self = other;
    }
}

impl TryPatch<u32> for Digits {
    type Staged = u32;
    type PatchErrors = Option<anyhow::Error>;

    fn stage(self, _: &u32) -> Result<u32, Self::PatchErrors> {
        self.parse()
    }

    fn apply(staged: u32, subject: &mut u32) {
        *subject = staged;
    }
}

impl Upgrade<u32> for Digits {
    type UpgradeErrors = Option<anyhow::Error>;

    fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
        Ok(())
    }

    fn upgrade<_Subject>(self) -> Result<u32, Self::UpgradeErrors> {
        self.parse()
    }
}

#[test]
fn nested_errors_need_not_implement_error() {
    #[optionized]
    #[derive(Debug, PartialEq)]
    struct Counts {
        #[optionize(nest = Digits)]
        wrapped: u32,
        #[optionize(flatten, nest = Digits)]
        flattened: u32,
        #[optionize(nest = Option::<Digits>)]
        optional: Option<u32>,
    }

    let patch = |text| CountsOptional {
        wrapped: Some(Digits(text)),
        flattened: Digits(text),
        optional: Some(Some(Digits(text))),
    };
    let counts = |value| Counts {
        wrapped: value,
        flattened: value,
        optional: Some(value),
    };
    let mut subject = patch("1").upgrade().unwrap();
    assert_eq!(subject, counts(1));
    subject.try_load(patch("2")).unwrap();
    assert_eq!(subject, counts(2));

    for errors in [
        patch("x").upgrade().unwrap_err(),
        subject.try_load(patch("x")).unwrap_err(),
    ] {
        let fields = errors.iter().map(|error| error.path().to_string());
        assert_eq!(
            fields.collect::<Vec<_>>(),
            ["wrapped", "flattened", "optional"]
        );
        // The box keeps the whole chain of sources.
        for error in &errors {
            let ErrorKind::Nested(source) = &error.kind else {
                panic!("expected a nested error");
            };
            assert_eq!(source.to_string(), "not a number");
            assert_eq!(
                source.source().unwrap().to_string(),
                "invalid digit found in string"
            );
        }
    }
    assert_eq!(subject, counts(2));
}

/// Fails to patch and to upgrade without reporting any error.
struct Silent;

impl Downgrade<Silent> for () {
    fn downgrade<_Object>(self) -> Silent {
        Silent
    }
}

impl Merge<()> for Silent {
    fn is_empty(&self) -> bool {
        true
    }

    fn merge(&mut self, _: Self) {}
}

impl TryPatch<()> for Silent {
    type Staged = ();
    type PatchErrors = Vec<std::io::Error>;

    fn stage(self, (): &()) -> Result<(), Self::PatchErrors> {
        Err(Vec::new())
    }

    fn apply((): (), (): &mut ()) {}
}

impl Upgrade<()> for Silent {
    type UpgradeErrors = Vec<std::io::Error>;

    fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
        Ok(())
    }

    fn upgrade<_Subject>(self) -> Result<(), Self::UpgradeErrors> {
        Err(Vec::new())
    }
}

#[test]
fn nested_failures_without_errors_still_fail_the_parent() {
    #[optionized]
    struct Quiet {
        label: String,
        #[optionize(nest = Silent)]
        child: (),
    }

    let patch = || QuietOptional {
        label: Some(String::from("new")),
        child: Some(Silent),
    };
    let mut subject = Quiet {
        label: String::from("old"),
        child: (),
    };
    assert!(subject.try_load(patch()).unwrap_err().is_empty());
    assert_eq!(subject.label, "old");
    assert!(patch().upgrade().err().unwrap().is_empty());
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
    assert!(matches!(errors[0].kind, ErrorKind::Missing));
}
