#![deny(deprecated)]

use optionize::{Downgrade, Load, Merge, Retain, Upgrade, optionized};

#[optionized]
#[derive(Debug, Default, PartialEq)]
struct Config {
    #[deprecated(note = "use enabled")]
    old: bool,
    enabled: bool,
}

#[optionized]
#[derive(Debug, Default, PartialEq)]
struct Tuple(#[deprecated] bool);

// The field is only deprecated in the generated object.
#[optionized]
#[derive(Debug, Default, PartialEq)]
struct Renamed {
    #[optionize(attrs(deprecated = "use enabled"))]
    old: bool,
}

#[deprecated]
#[derive(Debug, Default, PartialEq)]
struct Legacy;

// The type of the field is deprecated, and the struct allows this. The generated code uses the
// type as well, so it has to allow it, too.
#[optionized]
#[allow(deprecated)]
#[derive(Debug, Default, PartialEq)]
struct Holder {
    legacy: Legacy,
}

// The same, but the attributes are on the fields. The lint still applies to the other fields.
#[optionized]
#[derive(Debug, Default, PartialEq)]
struct Mixed {
    #[expect(deprecated)]
    legacy: Legacy,
    #[allow(deprecated)]
    #[optionize(as = bool, with(from = |_| Legacy, into = |_| true))]
    converted: Legacy,
    value: u32,
}

// Nothing is deprecated here, so there must not be any `allow(deprecated)` in the generated
// code. With `forbid`, that would be an error.
#[forbid(deprecated)]
mod forbidden {
    use optionize::optionized;

    #[optionized]
    #[derive(Debug, Default, PartialEq)]
    pub(super) struct Config {
        pub(super) value: u32,
    }
}

#[test]
fn generated_operations_can_access_deprecated_fields() {
    let mut subject = Config::default();
    let mut object = subject.downgrade();
    object.merge(ConfigOptional::default());
    assert!(!object.retain(&Config::default()));
    subject = Config::default();
    subject.load(object);
    assert_eq!(subject.downgrade().upgrade().unwrap(), Config::default());
    assert_eq!(
        Tuple::default().downgrade().upgrade().unwrap(),
        Tuple::default()
    );
}

#[test]
fn generated_operations_follow_deprecations_on_the_object_and_allowed_types() {
    assert_eq!(
        Renamed::default().downgrade().upgrade().unwrap(),
        Renamed::default()
    );
    let mut object = Holder::default().downgrade();
    assert!(!object.retain(&Holder::default()));
    object.merge(Holder::default().downgrade());
    assert_eq!(object.upgrade().unwrap(), Holder::default());
    let object = Mixed::default().downgrade();
    assert_eq!(object.converted, Some(true));
    assert_eq!(object.upgrade().unwrap(), Mixed::default());
}

#[test]
fn mappings_without_deprecations_compile_where_deprecated_is_forbidden() {
    let config = forbidden::ConfigOptional { value: Some(1) }
        .upgrade()
        .unwrap();
    assert_eq!(config, forbidden::Config { value: 1 });
}
