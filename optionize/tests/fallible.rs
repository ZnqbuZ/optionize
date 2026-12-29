use core::net::SocketAddr;
use core::num::ParseIntError;
use optionize::{
    Downgrade, Error, ErrorCollection, ErrorKind, FieldInfo, TryLoad, TryPatch, Upgrade, optionized,
};

fn parse_port(raw: String) -> Result<u16, ParseIntError> {
    raw.parse()
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Config {
    name: String,
    #[optionize(as = String, with(try_from = |raw: String| raw.parse::<SocketAddr>(), into = |addr| addr.to_string()))]
    addr: SocketAddr,
    #[optionize(as = String, with(try_from = parse_port, into = |port| port.to_string()))]
    port: u16,
}

fn config() -> Config {
    Config {
        name: "node".into(),
        addr: "127.0.0.1:80".parse().unwrap(),
        port: 80,
    }
}

fn converted(errors: &ErrorCollection) -> Vec<&'static str> {
    errors
        .iter()
        .map(|error| match error {
            Error {
                field: FieldInfo { subject: name, .. },
                kind: ErrorKind::Convert(_),
                ..
            } => *name,
            other => panic!("unexpected error: {other}"),
        })
        .collect()
}

#[test]
fn validate_passes_when_only_a_conversion_fails() {
    let patch = ConfigOptional {
        name: Some("node".into()),
        addr: Some("nowhere".into()),
        port: Some("80".into()),
    };
    assert!(patch.validate().is_ok());
    assert_eq!(converted(&patch.upgrade().unwrap_err()), ["addr"]);
}

#[test]
fn upgrade_reports_every_conversion_failure() {
    let errors = ConfigOptional {
        name: Some("node".into()),
        addr: Some("nowhere".into()),
        port: Some("http".into()),
    }
    .upgrade()
    .unwrap_err();
    assert_eq!(converted(&errors), ["addr", "port"]);
    assert!(errors.to_string().contains("Failed to convert field"));
    assert!(std::error::Error::source(&errors[1]).is_some());
}

#[test]
fn upgrade_converts_valid_fields() {
    let config = ConfigOptional {
        name: Some("node".into()),
        addr: Some("127.0.0.1:80".into()),
        port: Some("80".into()),
    }
    .upgrade()
    .unwrap();
    assert_eq!(config, self::config());
}

#[test]
fn missing_fields_are_reported_before_any_conversion() {
    let patch = ConfigOptional {
        name: None,
        addr: Some("nowhere".into()),
        port: None,
    };
    let errors = patch.validate().unwrap_err();
    assert_eq!(errors.len(), 2);
    let errors = patch.upgrade().unwrap_err();
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|e| matches!(e.kind, ErrorKind::Missing)));
}

#[test]
fn downgrade_is_infallible() {
    let patch = config().downgrade::<ConfigOptional>();
    assert_eq!(patch.addr.as_deref(), Some("127.0.0.1:80"));
    assert_eq!(patch.port.as_deref(), Some("80"));
}

#[test]
fn try_patch_and_try_load_apply_good_input() {
    let mut subject = config();
    ConfigOptional {
        name: None,
        addr: None,
        port: Some("8080".into()),
    }
    .try_patch(&mut subject)
    .unwrap();
    assert_eq!(subject.port, 8080);
    subject
        .try_load(ConfigOptional {
            name: Some("edge".into()),
            addr: Some("10.0.0.1:1".into()),
            port: None,
        })
        .unwrap();
    assert_eq!(subject.name, "edge");
    assert_eq!(subject.addr, "10.0.0.1:1".parse().unwrap());
}

#[test]
fn a_failed_patch_leaves_the_subject_unchanged() {
    let mut subject = config();
    let errors = subject
        .try_load(ConfigOptional {
            name: Some("edge".into()),
            addr: Some("nowhere".into()),
            port: Some("http".into()),
        })
        .unwrap_err();
    assert_eq!(converted(&errors), ["addr", "port"]);
    assert_eq!(subject, config());
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Defaults {
    #[optionize(as = String, with(try_from = parse_port, into = |port| port.to_string()), default = 8080)]
    port: u16,
}

#[test]
fn a_default_skips_the_conversion() {
    assert_eq!(
        DefaultsOptional { port: None }.upgrade().unwrap().port,
        8080
    );
    let errors = DefaultsOptional {
        port: Some("http".into()),
    }
    .upgrade()
    .unwrap_err();
    assert_eq!(converted(&errors), ["port"]);
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Bare {
    #[optionize(as = i64, with(try_from, into = i64::from))]
    small: u8,
}

#[test]
fn bare_try_from_uses_try_from() {
    assert_eq!(BareOptional { small: Some(7) }.upgrade().unwrap().small, 7);
    let errors = BareOptional { small: Some(300) }.upgrade().unwrap_err();
    assert_eq!(converted(&errors), ["small"]);
    assert_eq!(Bare { small: 3 }.downgrade().small, Some(3));
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Flat {
    #[optionize(flatten, as = String, with(try_from = parse_port, into = |port| port.to_string()))]
    port: u16,
}

#[test]
fn flattened_fallible_fields_always_convert() {
    let mut subject = Flat { port: 1 };
    let errors = subject
        .try_load(FlatOptional {
            port: "http".into(),
        })
        .unwrap_err();
    assert_eq!(converted(&errors), ["port"]);
    assert_eq!(subject.port, 1);
    subject.try_load(FlatOptional { port: "2".into() }).unwrap();
    assert_eq!(subject.port, 2);
    assert!(FlatOptional { port: "x".into() }.validate().is_ok());
    assert!(FlatOptional { port: "x".into() }.upgrade().is_err());
}

#[optionized]
#[derive(Debug)]
struct Renamed {
    #[optionize(name = "address", as = String, with(try_from = parse_port, into = |port| port.to_string()))]
    port: u16,
}

#[test]
fn renamed_fields_report_both_names() {
    let errors = RenamedOptional {
        address: Some("http".into()),
    }
    .upgrade()
    .unwrap_err();
    assert!(matches!(
        &errors[0],
        Error {
            field: FieldInfo {
                subject: "port",
                object: "address"
            },
            kind: ErrorKind::Convert(_),
            ..
        }
    ));
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Child {
    label: String,
    #[optionize(as = String, with(try_from = parse_port, into = |port| port.to_string()))]
    port: u16,
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Parent {
    name: String,
    #[optionize(nest = ChildOptional)]
    child: Child,
}

fn parent() -> Parent {
    Parent {
        name: "parent".into(),
        child: Child {
            label: "child".into(),
            port: 1,
        },
    }
}

#[test]
fn a_failing_fallible_nest_leaves_the_whole_tree_unchanged() {
    let mut subject = parent();
    let errors = subject
        .try_load(ParentOptional {
            name: Some("renamed".into()),
            child: Some(ChildOptional {
                label: Some("relabelled".into()),
                port: Some("http".into()),
            }),
        })
        .unwrap_err();
    assert_eq!(errors.len(), 1);
    let Error {
        field,
        kind: ErrorKind::Nested(source),
        ..
    } = &errors[0]
    else {
        panic!("expected a nested error");
    };
    assert!(matches!(
        field,
        FieldInfo {
            subject: "child",
            object: "child"
        }
    ));
    assert!(matches!(
        source.downcast_ref::<Error>(),
        Some(Error {
            field: FieldInfo {
                subject: "port",
                object: "port"
            },
            kind: ErrorKind::Convert(_),
            ..
        })
    ));
    assert_eq!(subject, parent());
}

#[test]
fn a_fallible_nest_applies_every_level_on_success() {
    let mut subject = parent();
    subject
        .try_load(ParentOptional {
            name: Some("renamed".into()),
            child: Some(ChildOptional {
                label: None,
                port: Some("9".into()),
            }),
        })
        .unwrap();
    assert_eq!(subject.name, "renamed");
    assert_eq!(subject.child.label, "child");
    assert_eq!(subject.child.port, 9);
}

#[test]
fn every_kind_of_error_can_be_matched_without_a_wildcard() {
    let child = |port: Option<&str>| ChildOptional {
        label: Some("child".into()),
        port: port.map(Into::into),
    };
    let missing = child(None).upgrade().unwrap_err();
    let convert = child(Some("http")).upgrade().unwrap_err();
    let nested = ParentOptional {
        name: Some("parent".into()),
        child: Some(child(None)),
    }
    .upgrade()
    .unwrap_err();
    let kinds = [missing, convert, nested].map(|errors| match errors[0].kind {
        ErrorKind::Missing => "missing",
        ErrorKind::Nested(_) => "nested",
        ErrorKind::Convert(_) => "convert",
    });
    assert_eq!(kinds, ["missing", "convert", "nested"]);
}

#[test]
fn upgrading_a_fallible_nest_reports_the_child_failure() {
    let errors = ParentOptional {
        name: Some("parent".into()),
        child: Some(ChildOptional {
            label: Some("child".into()),
            port: Some("http".into()),
        }),
    }
    .upgrade()
    .unwrap_err();
    assert!(matches!(errors[0].kind, ErrorKind::Nested(_)));
}

mod model {
    #[derive(Debug, PartialEq)]
    pub struct Config {
        pub port: u16,
    }
}

#[optionized]
#[optionize(subject = model::Config)]
struct ConfigPatch {
    #[optionize(as = u16, with(from = |port| port.to_string(), try_into = |raw: String| raw.parse::<u16>()))]
    port: Option<String>,
}

#[test]
fn reverse_mode_converts_through_try_into() {
    let mut subject = model::Config { port: 1 };
    subject
        .try_load(ConfigPatch {
            port: Some("2".into()),
        })
        .unwrap();
    assert_eq!(subject.port, 2);
    let errors = subject
        .try_load(ConfigPatch {
            port: Some("http".into()),
        })
        .unwrap_err();
    assert_eq!(converted(&errors), ["port"]);
    assert_eq!(subject.port, 2);
    let patch = subject.downgrade::<ConfigPatch>();
    assert_eq!(patch.port.as_deref(), Some("2"));
}

#[test]
fn reverse_mode_converts_types_with_parameters() {
    struct Raw<'v, Label>(Label, &'v str);

    #[derive(Debug, PartialEq)]
    struct Endpoint<Label>(Label, u16);

    impl<Label> TryFrom<Raw<'_, Label>> for Endpoint<Label> {
        type Error = ParseIntError;

        fn try_from(Raw(label, port): Raw<'_, Label>) -> Result<Self, Self::Error> {
            Ok(Self(label, port.parse()?))
        }
    }

    struct Server<Label> {
        endpoint: Endpoint<Label>,
    }

    #[optionized]
    #[optionize(subject = "Server<Label>")]
    struct ServerPatch<'v, Label> {
        #[optionize(as = "Endpoint<Label>", with(try_into))]
        endpoint: Option<Raw<'v, Label>>,
    }

    let patch = |port| ServerPatch {
        endpoint: Some(Raw('a', port)),
    };
    let mut server = patch("1").upgrade().unwrap();
    let errors = server.try_load(patch("http")).unwrap_err();
    assert_eq!(converted(&errors), ["endpoint"]);
    assert_eq!(server.endpoint, Endpoint('a', 1));
    server.try_load(patch("2")).unwrap();
    assert_eq!(server.endpoint, Endpoint('a', 2));
}

// A struct with a type parameter and a fallible field.
#[optionized]
struct Labelled<Label> {
    label: Label,
    #[optionize(as = String, with(try_from = parse_port, into = |port| port.to_string()))]
    port: u16,
}

#[test]
fn generic_structs_can_have_fallible_fields() {
    let mut subject = Labelled {
        label: 'a',
        port: 1,
    };
    subject
        .try_load(LabelledOptional {
            label: Some('b'),
            port: Some("5".into()),
        })
        .unwrap();
    assert_eq!((subject.label, subject.port), ('b', 5));
    assert!(
        subject
            .try_load(LabelledOptional {
                label: Some('c'),
                port: Some("x".into()),
            })
            .is_err()
    );
    assert_eq!((subject.label, subject.port), ('b', 5));
}

mod private {
    use optionize::optionized;

    // `Staged` is public. The compiler reports an error if the private type of a field is
    // visible in it.
    struct Secret(u16);

    impl TryFrom<String> for Secret {
        type Error = core::num::ParseIntError;

        fn try_from(raw: String) -> Result<Self, Self::Error> {
            raw.parse().map(Secret)
        }
    }

    impl From<Secret> for String {
        fn from(secret: Secret) -> Self {
            secret.0.to_string()
        }
    }

    #[optionized]
    pub struct Config {
        #[optionize(as = String, with(try_from))]
        secret: Secret,
    }

    pub fn load(raw: &str) -> Result<u16, optionize::ErrorCollection> {
        use optionize::TryLoad;
        let mut config = Config { secret: Secret(0) };
        config.try_load(ConfigOptional {
            secret: Some(raw.into()),
        })?;
        Ok(config.secret.0)
    }
}

#[test]
fn public_structs_can_stage_private_field_types() {
    assert_eq!(private::load("7").unwrap(), 7);
    assert!(private::load("x").is_err());
}

fn parse_anyhow(raw: String) -> anyhow::Result<u16> {
    raw.parse().map_err(anyhow::Error::from)
}

#[optionized]
#[derive(Debug, PartialEq)]
struct AnyhowConverted {
    #[optionize(as = String, with(try_from = parse_anyhow, into = |port: u16| port.to_string()))]
    port: u16,
}

#[test]
fn anyhow_errors_need_not_implement_error() {
    assert_eq!(
        AnyhowConvertedOptional {
            port: Some("7".into())
        }
        .upgrade()
        .unwrap()
        .port,
        7
    );
    let errors = AnyhowConvertedOptional {
        port: Some("x".into()),
    }
    .upgrade()
    .unwrap_err();
    assert_eq!(converted(&errors), ["port"]);
    assert!(std::error::Error::source(&errors[0]).is_some());
}

mod anyhow_try_from {
    #[derive(Debug)]
    pub struct Raw(pub String);
    #[derive(Debug)]
    pub struct Port(pub u16);

    impl TryFrom<Raw> for Port {
        type Error = anyhow::Error;

        fn try_from(raw: Raw) -> Result<Self, Self::Error> {
            raw.0.parse().map(Self).map_err(anyhow::Error::from)
        }
    }

    impl From<Port> for Raw {
        fn from(port: Port) -> Self {
            Self(port.0.to_string())
        }
    }
}

#[optionized]
#[derive(Debug)]
struct BareAnyhow {
    #[optionize(as = anyhow_try_from::Raw, with(try_from))]
    port: anyhow_try_from::Port,
}

#[test]
fn bare_try_from_accepts_anyhow_errors() {
    assert_eq!(
        BareAnyhowOptional {
            port: Some(anyhow_try_from::Raw("7".into()))
        }
        .upgrade()
        .unwrap()
        .port
        .0,
        7
    );
    let errors = BareAnyhowOptional {
        port: Some(anyhow_try_from::Raw("x".into())),
    }
    .upgrade()
    .unwrap_err();
    assert_eq!(converted(&errors), ["port"]);
}
