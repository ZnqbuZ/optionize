//! Patches that keep absent, null, and present fields apart, with attributes added
//! to every wrapped field.

use optionize::optionized;
use optionize_test_models as models;
use serde::{Deserialize, Deserializer, Serialize};

fn supplied<'de, D: Deserializer<'de>, Value: Deserialize<'de>>(
    value: D,
) -> Result<Option<Value>, D::Error> {
    Value::deserialize(value).map(Some)
}

#[optionized]
#[optionize(wrapped(attrs(
    ..,
    serde(default, deserialize_with = "supplied", skip_serializing_if = "Option::is_none")
)))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Tls {
    cert: String,
}

fn default_port() -> u16 {
    80
}

#[optionized]
#[optionize(wrapped(attrs(
    ..,
    -serde,
    serde(default, deserialize_with = "supplied", skip_serializing_if = "Option::is_none")
)))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Config {
    host: String,
    label: Option<String>,
    // This function returns the type of the field in the subject. The type in the object is
    // different, so the object must not inherit this attribute.
    #[serde(default = "default_port")]
    port: u16,
    #[optionize(attrs(.., serde(rename = "certificate")))]
    #[optionize(nest)]
    tls: Tls,
    #[optionize(nest)]
    fallback: Option<Tls>,
    #[optionize(flatten)]
    #[serde(default)]
    verbose: bool,
}

fn patch() -> ConfigOptional {
    ConfigOptional {
        host: None,
        label: None,
        port: None,
        tls: None,
        fallback: None,
        verbose: false,
    }
}

#[test]
fn absent_null_and_present_fields_stay_apart() {
    let tls = |cert: Option<&str>| TlsOptional {
        cert: cert.map(Into::into),
    };
    for (json, expected) in [
        (r#"{"verbose":false}"#, patch()),
        (
            r#"{"label":null,"verbose":false}"#,
            ConfigOptional {
                label: Some(None),
                ..patch()
            },
        ),
        (
            r#"{"host":"a","label":"b","port":0,"verbose":true}"#,
            ConfigOptional {
                host: Some("a".into()),
                label: Some(Some("b".into())),
                port: Some(0),
                verbose: true,
                ..patch()
            },
        ),
        (
            r#"{"certificate":{},"fallback":null,"verbose":false}"#,
            ConfigOptional {
                tls: Some(tls(None)),
                fallback: Some(None),
                ..patch()
            },
        ),
        (
            r#"{"fallback":{"cert":"c"},"verbose":false}"#,
            ConfigOptional {
                fallback: Some(Some(tls(Some("c")))),
                ..patch()
            },
        ),
    ] {
        assert_eq!(
            serde_json::from_str::<ConfigOptional>(json).unwrap(),
            expected
        );
        assert_eq!(serde_json::to_string(&expected).unwrap(), json);
    }
    assert_eq!(
        serde_json::from_str::<ConfigOptional>("{}").unwrap(),
        patch()
    );
}

#[test]
fn null_is_no_value_for_fields_that_cannot_be_cleared() {
    for json in [r#"{"host":null}"#, r#"{"certificate":null}"#] {
        assert!(serde_json::from_str::<ConfigOptional>(json).is_err());
    }
}

#[test]
fn declared_objects_get_the_attributes_too() {
    #[optionized]
    #[optionize(
        subject = models::Subject,
        partial,
        wrapped(attrs(serde(default, deserialize_with = "supplied")))
    )]
    #[derive(Deserialize)]
    struct Patch {
        optional: Option<Option<u32>>,
        count: Option<u32>,
        #[optionize(skip)]
        enabled: bool,
        #[optionize(skip)]
        label: String,
    }

    let patch = serde_json::from_str::<Patch>(r#"{"optional":null}"#).unwrap();
    assert_eq!((patch.optional, patch.count), (Some(None), None));
}
