use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use optionize::{Downgrade, Load, Merge, Patch, TryLoad, TryPatch, optionized};

#[optionized]
#[derive(Debug, PartialEq, Clone)]
struct Endpoint {
    host: String,
    port: u16,
}

#[optionized]
#[derive(Debug, PartialEq, Clone)]
struct Config {
    name: String,
    #[optionize(nest = EndpointOptional)]
    endpoint: Endpoint,
}

fn config() -> Config {
    Config {
        name: "node".into(),
        endpoint: Endpoint {
            host: "localhost".into(),
            port: 80,
        },
    }
}

#[test]
fn downgrade_infers_its_object_without_an_annotation() {
    let patch = Config {
        name: "node".into(),
        endpoint: Endpoint {
            host: "localhost".into(),
            port: 80,
        },
    }
    .downgrade();
    assert_eq!(patch.name.as_deref(), Some("node"));
    let mut subject = config();
    subject.name = "other".into();
    subject.load(patch);
    assert_eq!(subject.name, "node");
}

#[test]
fn try_patch_applies_a_generated_object_and_returns_ok() {
    let mut subject = config();
    let patch = ConfigOptional {
        name: Some("edge".into()),
        endpoint: None,
    };
    assert!(patch.try_patch(&mut subject).is_ok());
    assert_eq!(subject.name, "edge");
    assert_eq!(subject.endpoint.port, 80);
}

#[test]
fn try_load_applies_a_generated_object_and_returns_ok() {
    let mut subject = config();
    let patch = ConfigOptional {
        name: None,
        endpoint: Some(EndpointOptional {
            host: None,
            port: Some(8080),
        }),
    };
    subject.try_load(patch).unwrap();
    assert_eq!(subject.endpoint.port, 8080);
}

#[test]
fn nested_patch_preserves_omitted_children() {
    let mut subject = config();
    ConfigOptional {
        name: None,
        endpoint: Some(EndpointOptional {
            host: Some("gateway".into()),
            port: None,
        }),
    }
    .patch(&mut subject);
    assert_eq!(subject.name, "node");
    assert_eq!(subject.endpoint.host, "gateway");
    assert_eq!(subject.endpoint.port, 80);
}

#[test]
fn load_and_downgrade_still_work() {
    let mut subject = config();
    subject.load(ConfigOptional {
        name: Some("edge".into()),
        endpoint: None,
    });
    assert_eq!(subject.name, "edge");

    let patch = subject.downgrade::<ConfigOptional>();
    assert_eq!(patch.endpoint.unwrap().port, Some(80));
}

#[test]
fn a_parent_of_infallible_children_patches_infallibly() {
    // The parent implements `Patch` because its nested object does. The user need not declare
    // this.
    fn infallible<Object: Patch<Subject>, Subject>() {}
    infallible::<ConfigOptional, Config>();
}

/// A patch that parses its text in `stage`. If the text is invalid, the subject has not been
/// changed yet.
struct Parsed {
    name: String,
    port: String,
}

struct Valid {
    name: String,
    port: u16,
}

#[derive(Debug, PartialEq)]
struct Rejected(String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "rejected `{}`", self.0)
    }
}

impl std::error::Error for Rejected {}

struct Plain {
    name: String,
    port: u16,
}

impl TryPatch<Plain> for Parsed {
    type Staged = Valid;
    type PatchErrors = Vec<Rejected>;

    fn stage(self, _: &Plain) -> Result<Valid, Vec<Rejected>> {
        let port = self
            .port
            .parse()
            .map_err(|_| vec![Rejected(self.port.clone())])?;
        Ok(Valid {
            name: self.name,
            port,
        })
    }

    fn apply(staged: Valid, subject: &mut Plain) {
        subject.name = staged.name;
        subject.port = staged.port;
    }
}

impl TryLoad<Parsed> for Plain {}

#[test]
fn a_failed_stage_leaves_the_subject_unchanged() {
    let mut subject = Plain {
        name: "node".into(),
        port: 80,
    };
    let error = Parsed {
        name: "edge".into(),
        port: "not a port".into(),
    }
    .try_patch(&mut subject)
    .unwrap_err();
    assert_eq!(error, [Rejected("not a port".into())]);
    assert_eq!((subject.name.as_str(), subject.port), ("node", 80));

    Parsed {
        name: "edge".into(),
        port: "8080".into(),
    }
    .try_patch(&mut subject)
    .unwrap();
    assert_eq!((subject.name.as_str(), subject.port), ("edge", 8080));
}

#[test]
fn load_does_not_hide_the_method_of_another_type() {
    let value = Arc::new(AtomicU32::new(7));
    assert_eq!(value.load(Ordering::Relaxed), 7);
}

#[test]
fn a_bound_on_the_subject_covers_what_loading_requires() {
    fn load<Subject: Load<Object>, Object>(subject: &mut Subject, object: Object) {
        subject.load(object);
    }

    fn try_load<Subject: TryLoad<Object>, Object>(subject: &mut Subject, object: Object) -> bool {
        subject.try_load(object).is_ok()
    }

    let port = |port| EndpointOptional {
        host: None,
        port: Some(port),
    };
    let mut subject = Endpoint {
        host: "localhost".into(),
        port: 80,
    };
    load(&mut subject, port(8080));
    assert_eq!(subject.port, 8080);
    assert!(try_load(&mut subject, port(9090)));
    assert_eq!(subject.port, 9090);
}

#[test]
fn try_load_reports_the_patch_errors_of_the_object() {
    let mut subject = Plain {
        name: "node".into(),
        port: 80,
    };
    let error = subject
        .try_load(Parsed {
            name: "edge".into(),
            port: "x".into(),
        })
        .unwrap_err();
    assert_eq!(error, [Rejected("x".into())]);
    assert_eq!(subject.name, "node");
}

/// A patch that can only increase the port. Whether it fails depends on the port of the
/// subject.
struct Raise(u16);

impl TryPatch<Plain> for Raise {
    type Staged = u16;
    type PatchErrors = Vec<Rejected>;

    fn stage(self, subject: &Plain) -> Result<u16, Vec<Rejected>> {
        if self.0 > subject.port {
            Ok(self.0)
        } else {
            Err(vec![Rejected(self.0.to_string())])
        }
    }

    fn apply(port: u16, subject: &mut Plain) {
        subject.port = port;
    }
}

#[test]
fn staging_can_check_the_patch_against_the_subject() {
    let mut subject = Plain {
        name: "node".into(),
        port: 80,
    };
    Raise(81).try_patch(&mut subject).unwrap();
    assert_eq!(subject.port, 81);
    let error = Raise(80).try_patch(&mut subject).unwrap_err();
    assert_eq!(error, [Rejected("80".into())]);
    assert_eq!(subject.port, 81);
}

/// An object that cannot patch: it implements neither `TryPatch` nor `Patch`.
struct Never;

impl Downgrade<Never> for Plain {
    fn downgrade<_Object>(self) -> Never {
        Never
    }
}

impl Merge<Plain> for Never {
    fn is_empty(&self) -> bool {
        true
    }

    fn merge(&mut self, _: Self) {}
}

#[test]
fn a_fallible_object_can_still_downgrade() {
    // `Downgrade` does not require anything of the object.
    let _ = Plain {
        name: String::new(),
        port: 0,
    }
    .downgrade::<Never>();
}
