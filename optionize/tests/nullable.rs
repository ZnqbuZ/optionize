//! Optional nested structs. A patch can leave such a struct unchanged, remove it, patch it, or
//! create it.

use optionize::{
    Downgrade, Error, ErrorKind, FieldInfo, Merge, Retain, TryLoad, TryPatch, Upgrade, optionized,
};

#[optionized]
#[derive(Debug, Clone, PartialEq)]
struct Tls {
    cert: String,
    #[optionize(default = 443)]
    port: u16,
}

#[optionized]
#[derive(Debug, Clone, PartialEq)]
struct Config {
    name: String,
    #[optionize(nest)]
    tls: Option<Tls>,
}

fn tls(cert: &str, port: u16) -> Option<Tls> {
    Some(Tls {
        cert: cert.into(),
        port,
    })
}

fn tls_patch(cert: Option<&str>, port: Option<u16>) -> Option<Option<TlsOptional>> {
    Some(Some(TlsOptional {
        cert: cert.map(Into::into),
        port,
    }))
}

fn config(tls: Option<Tls>) -> Config {
    Config {
        name: "old".into(),
        tls,
    }
}

fn patch(tls: Option<Option<TlsOptional>>) -> ConfigOptional {
    ConfigOptional {
        name: Some("new".into()),
        tls,
    }
}

#[test]
fn updates_leave_clear_patch_or_create_the_child() {
    let present = tls("a", 1);
    for (update, from_present, from_absent) in [
        (None, tls("a", 1), None),
        (Some(None), None, None),
        (tls_patch(Some("b"), None), tls("b", 1), tls("b", 443)),
        (tls_patch(Some("b"), Some(2)), tls("b", 2), tls("b", 2)),
    ] {
        for (before, after) in [(&present, from_present), (&None, from_absent)] {
            let mut subject = config(before.clone());
            subject.try_load(patch(update.clone())).unwrap();
            assert_eq!(subject.name, "new");
            assert_eq!(subject.tls, after, "{before:?} with {update:?}");
        }
    }
}

#[test]
fn creating_a_child_from_an_incomplete_patch_changes_nothing() {
    let mut subject = config(None);
    let errors = subject
        .try_load(patch(tls_patch(None, Some(2))))
        .unwrap_err();
    let [
        Error {
            field,
            kind: ErrorKind::Nested(source),
            ..
        },
    ] = errors.as_slice()
    else {
        panic!("unexpected errors: {errors}");
    };
    assert!(matches!(
        field,
        FieldInfo {
            subject: "tls",
            object: "tls"
        }
    ));
    assert!(matches!(
        source.downcast_ref(),
        Some(Error {
            field: FieldInfo {
                subject: "cert",
                object: "cert"
            },
            kind: ErrorKind::Missing,
            ..
        })
    ));
    assert_eq!(subject, config(None));
}

#[test]
fn optional_structs_load_without_a_parent() {
    let mut subject = None;
    let update = |cert, port| tls_patch(cert, port).unwrap();
    assert!(subject.try_load(update(None, Some(2))).is_err());
    assert_eq!(subject, None);
    subject.try_load(update(Some("a"), Some(2))).unwrap();
    subject.try_load(update(None, Some(3))).unwrap();
    assert_eq!(subject, tls("a", 3));
    subject.try_load(None).unwrap();
    assert_eq!(subject, None);
}

#[test]
fn applying_to_another_subject_does_what_staging_decided() {
    let apply = |update, staged_for: Option<Tls>, applied_to: Option<Tls>| {
        let staged = patch(update).stage(&config(staged_for)).unwrap();
        let mut subject = config(applied_to);
        <ConfigOptional as TryPatch<Config>>::apply(staged, &mut subject);
        assert_eq!(subject.name, "new");
        subject.tls
    };
    let update = || tls_patch(Some("b"), None);
    // If the subject has a nested struct, `apply` patches it, even if `stage` has seen another
    // one.
    assert_eq!(apply(update(), tls("a", 1), tls("c", 2)), tls("b", 2));
    // `stage` has decided to patch the nested struct, but this subject has none, so nothing
    // happens.
    assert_eq!(apply(update(), tls("a", 1), None), None);
    // `stage` has created a complete nested struct, which replaces the one in this subject.
    assert_eq!(apply(update(), None, tls("c", 2)), tls("b", 443));
    assert_eq!(apply(Some(None), None, tls("c", 2)), None);
}

#[test]
fn upgrading_and_downgrading_preserve_absent_children() {
    for child in [None, tls("a", 1)] {
        let patch = config(child.clone()).downgrade::<ConfigOptional>();
        assert!(patch.tls.is_some());
        patch.validate().unwrap();
        assert_eq!(patch.upgrade().unwrap(), config(child));
    }
    // Upgrading fails if there is no update for the nested struct, or if the update is
    // incomplete.
    for incomplete in [None, tls_patch(None, None)] {
        assert_eq!(patch(incomplete.clone()).validate().unwrap_err().len(), 1);
        assert_eq!(patch(incomplete).upgrade().unwrap_err().len(), 1);
    }
}

#[test]
fn merging_combines_patches_and_replaces_clears() {
    let merged = |mut first: ConfigOptional, second| {
        first.merge(patch(second));
        first.tls
    };
    let first = || patch(tls_patch(Some("a"), None));
    assert_eq!(merged(first(), None), tls_patch(Some("a"), None));
    assert_eq!(merged(first(), Some(None)), Some(None));
    assert_eq!(
        merged(first(), tls_patch(None, Some(2))),
        tls_patch(Some("a"), Some(2))
    );
    // The first patch removes the nested struct, and the second patches it. Only the second
    // remains, so an existing struct is patched and not replaced.
    assert_eq!(
        merged(patch(Some(None)), tls_patch(None, Some(2))),
        tls_patch(None, Some(2))
    );
}

#[test]
fn retain_compares_children_and_their_absence() {
    let remaining = |update, baseline: Option<Tls>| {
        let mut patch = ConfigOptional {
            name: None,
            tls: update,
        };
        let remains = patch.retain(&config(baseline));
        assert_eq!(patch.tls.is_some(), remains);
        patch.tls
    };
    assert_eq!(remaining(Some(None), None), None);
    assert_eq!(remaining(Some(None), tls("a", 1)), Some(None));
    assert_eq!(remaining(tls_patch(Some("a"), Some(1)), tls("a", 1)), None);
    assert_eq!(
        remaining(tls_patch(Some("a"), Some(2)), tls("a", 1)),
        tls_patch(None, Some(2))
    );
    // The subject has no nested struct, so the patch has to create it, and needs all of its
    // fields.
    assert_eq!(
        remaining(tls_patch(Some("a"), Some(1)), None),
        tls_patch(Some("a"), Some(1))
    );

    // A baseline without an update for the nested struct does not know whether there is one, so
    // the patch keeps its update.
    let mut update = patch(Some(None));
    assert!(update.retain(&patch(None)));
    assert!(!update.retain(&patch(Some(None))));
}

#[test]
fn flattened_and_deeply_optional_children_nest() {
    #[optionized]
    #[derive(Debug, PartialEq)]
    struct Server {
        #[optionize(flatten, nest)]
        tls: Option<Tls>,
        #[optionize(nest, default)]
        config: Option<Config>,
    }

    let mut subject = ServerOptional {
        tls: None,
        config: None,
    }
    .upgrade()
    .unwrap();
    assert_eq!(
        subject,
        Server {
            tls: None,
            config: None
        }
    );
    // There is always a patch for the flattened struct. For the other one, creating it also
    // creates the struct nested in it.
    subject
        .try_load(ServerOptional {
            tls: tls_patch(Some("a"), None).unwrap(),
            config: Some(Some(patch(tls_patch(Some("b"), Some(2))))),
        })
        .unwrap();
    assert_eq!(subject.tls, tls("a", 443));
    assert_eq!(subject.config.as_ref().unwrap().tls, tls("b", 2));
    subject
        .try_load(ServerOptional {
            tls: None,
            config: Some(Some(ConfigOptional {
                name: None,
                tls: Some(None),
            })),
        })
        .unwrap();
    assert_eq!(subject.tls, None);
    assert_eq!(subject.config.unwrap().tls, None);
}

#[test]
fn borrowed_objects_nest_optional_children() {
    #[optionized]
    #[optionize(name = "&{}Raw")]
    #[derive(Debug, PartialEq)]
    struct Port {
        #[optionize(as = String, with(try_from = |raw: &String| raw.parse::<u16>()))]
        number: u16,
    }

    #[optionized]
    #[optionize(name = "&{}Raw")]
    #[derive(Debug, PartialEq)]
    struct Host {
        #[optionize(nest)]
        port: Option<Port>,
    }

    let raw = |number: Option<&str>| HostRaw {
        port: Some(Some(PortRaw {
            number: number.map(Into::into),
        })),
    };
    let host = |number| Host {
        port: Some(Port { number }),
    };
    assert_eq!((&raw(Some("1"))).upgrade().unwrap(), host(1));
    assert!((&raw(Some("x"))).upgrade().is_err());

    let mut subject = Host { port: None };
    for invalid in [None, Some("x")] {
        assert!(subject.try_load(&raw(invalid)).is_err());
        assert_eq!(subject, Host { port: None });
    }
    subject.try_load(&raw(Some("2"))).unwrap();
    assert_eq!(subject, host(2));
    subject.try_load(&HostRaw { port: Some(None) }).unwrap();
    assert_eq!(subject, Host { port: None });

    let raw = raw(Some("3")).port.unwrap();
    subject.port.try_load(&raw).unwrap();
    assert_eq!(subject, host(3));
}

#[test]
fn external_subjects_nest_optional_children() {
    mod model {
        #[derive(Debug, PartialEq)]
        pub struct Tls {
            pub cert: String,
        }

        #[derive(Debug, PartialEq)]
        pub struct Config {
            pub tls: Option<Tls>,
        }
    }

    #[optionized]
    #[optionize(subject = model::Tls)]
    struct CertPatch {
        cert: Option<String>,
    }

    #[optionized]
    #[optionize(subject = model::Config)]
    struct ServerPatch {
        #[optionize(nest = Option::<model::Tls>)]
        tls: Option<Option<CertPatch>>,
    }

    let mut subject = model::Config { tls: None };
    let patch = || ServerPatch {
        tls: Some(Some(CertPatch {
            cert: Some("a".into()),
        })),
    };
    subject.try_load(patch()).unwrap();
    assert_eq!(subject.tls.as_ref().unwrap().cert, "a");
    assert!(!patch().retain(&subject));
}

/// An object written by hand, with its own type for the collection of errors.
#[derive(Debug, PartialEq)]
struct Text(&'static str);

impl Downgrade<Text> for u32 {
    fn downgrade<_Object>(self) -> Text {
        Text("")
    }
}

impl Merge<u32> for Text {
    fn is_empty(&self) -> bool {
        false
    }

    fn merge(&mut self, other: Self) {
        *self = other;
    }
}

impl TryPatch<u32> for Text {
    type Staged = u32;
    type PatchErrors = Option<core::num::ParseIntError>;

    fn stage(self, _: &u32) -> Result<u32, Self::PatchErrors> {
        self.0.parse().map_err(Some)
    }

    fn apply(staged: u32, subject: &mut u32) {
        *subject = staged;
    }
}

impl Upgrade<u32> for Text {
    type UpgradeErrors = Option<core::num::ParseIntError>;

    fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
        Ok(())
    }

    fn upgrade<_Subject>(self) -> Result<u32, Self::UpgradeErrors> {
        self.0.parse().map_err(Some)
    }
}

#[test]
fn hand_written_objects_nest_as_optional_children() {
    #[optionized]
    struct Counter {
        #[optionize(nest = Option::<Text>)]
        count: Option<u32>,
    }

    let mut subject = Counter { count: None };
    let update = |text| CounterOptional {
        count: Some(Some(Text(text))),
    };
    for (text, expected) in [("1", Some(1)), ("2", Some(2))] {
        subject.try_load(update(text)).unwrap();
        assert_eq!(subject.count, expected);
        let errors = subject.try_load(update("x")).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(subject.count, expected);
    }
}

/// This object has different error types for patching and upgrading. If an optional struct is
/// created by upgrading, the errors are converted into those of patching.
#[test]
fn upgrading_errors_convert_into_patching_errors() {
    #[derive(Debug, PartialEq)]
    struct Port(u16);
    struct PortPatch(Option<u16>);

    #[derive(Debug)]
    enum Failure {
        Missing,
        Privileged,
    }
    #[derive(Debug)]
    struct Missing;

    impl std::fmt::Display for Failure {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }
    impl std::error::Error for Failure {}
    impl std::fmt::Display for Missing {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }
    impl std::error::Error for Missing {}

    struct Failures(Failure);
    impl IntoIterator for Failures {
        type Item = Failure;
        type IntoIter = std::iter::Once<Failure>;
        fn into_iter(self) -> Self::IntoIter {
            std::iter::once(self.0)
        }
    }
    impl From<Option<Missing>> for Failures {
        fn from(_: Option<Missing>) -> Self {
            Self(Failure::Missing)
        }
    }

    impl Upgrade<Port> for PortPatch {
        type UpgradeErrors = Option<Missing>;
        fn validate<_Subject>(&self) -> Result<(), Self::UpgradeErrors> {
            self.0.map(|_| ()).ok_or(Some(Missing))
        }
        fn upgrade<_Subject>(self) -> Result<Port, Self::UpgradeErrors> {
            self.0.map(Port).ok_or(Some(Missing))
        }
    }
    impl TryPatch<Port> for PortPatch {
        type Staged = Option<u16>;
        type PatchErrors = Failures;
        fn stage(self, _: &Port) -> Result<Self::Staged, Self::PatchErrors> {
            match self.0 {
                Some(..1024) => Err(Failures(Failure::Privileged)),
                port => Ok(port),
            }
        }
        fn apply(staged: Self::Staged, subject: &mut Port) {
            if let Some(port) = staged {
                subject.0 = port;
            }
        }
    }

    let stage = |port, mut subject: Option<Port>| {
        let result = Some(PortPatch(port)).try_patch(&mut subject);
        (subject, result.map_err(|failures| failures.0.to_string()))
    };
    assert_eq!(stage(Some(8080), None), (Some(Port(8080)), Ok(())));
    assert_eq!(stage(None, None), (None, Err("Missing".into())));
    assert_eq!(
        stage(Some(80), Some(Port(8080))),
        (Some(Port(8080)), Err("Privileged".into()))
    );
}
