use core::net::SocketAddr;
use core::num::ParseIntError;
use optionize::{
    Downgrade, Error, ErrorKind, FieldInfo, Load, Merge, Patch, TryLoad, TryPatch, Upgrade,
    optionized,
};

// The conversion receives `&String`, the type of the raw field.
#[allow(clippy::ptr_arg)]
fn parse_port(raw: &String) -> Result<u16, ParseIntError> {
    raw.parse()
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq, Clone)]
struct Config {
    name: String,
    #[optionize(as = String, with(try_from = |raw: &String| raw.parse::<SocketAddr>(), into = |addr| addr.to_string()))]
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

fn raw(addr: &str, port: &str) -> ConfigRaw {
    ConfigRaw {
        name: Some("node".into()),
        addr: Some(addr.into()),
        port: Some(port.into()),
    }
}

fn converted(errors: &optionize::ErrorCollection) -> Vec<&'static str> {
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
fn upgrade_leaves_the_raw_value_usable() {
    let raw = raw("127.0.0.1:80", "80");
    assert_eq!((&raw).upgrade().unwrap(), config());
    assert!(Upgrade::<Config>::validate(&&raw).is_ok());
    // Upgrading has not consumed the raw value, so it can be repeated.
    assert_eq!((&raw).upgrade().unwrap(), config());
    assert_eq!(raw.name.as_deref(), Some("node"));
}

#[test]
fn a_failed_conversion_leaves_the_raw_value_fixable() {
    let mut raw = raw("nowhere", "http");
    let errors = (&raw).upgrade().unwrap_err();
    assert_eq!(converted(&errors), ["addr", "port"]);
    assert!(std::error::Error::source(&errors[0]).is_some());

    raw.addr = Some("127.0.0.1:80".into());
    raw.port = Some("80".into());
    assert_eq!((&raw).upgrade().unwrap(), config());
}

#[test]
fn missing_fields_are_still_reported() {
    let raw = ConfigRaw {
        name: None,
        addr: Some("nowhere".into()),
        port: None,
    };
    let errors = (&raw).upgrade().unwrap_err();
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|e| matches!(e.kind, ErrorKind::Missing)));
}

#[test]
fn try_load_borrows_the_raw_value() {
    let mut subject = config();
    let mut raw = raw("nowhere", "8080");
    raw.name = Some("edge".into());
    let errors = subject.try_load(&raw).unwrap_err();
    assert_eq!(converted(&errors), ["addr"]);
    assert_eq!(subject, config());

    raw.addr = Some("10.0.0.1:1".into());
    subject.try_load(&raw).unwrap();
    assert_eq!(subject.name, "edge");
    assert_eq!(subject.port, 8080);
    assert_eq!(subject.addr, "10.0.0.1:1".parse().unwrap());
}

#[test]
fn downgrade_and_merge_use_the_owned_struct() {
    let mut raw = config().downgrade::<ConfigRaw>();
    assert_eq!(raw.port.as_deref(), Some("80"));
    raw.merge(ConfigRaw {
        name: Some("edge".into()),
        addr: None,
        port: None,
    });
    assert_eq!(raw.name.as_deref(), Some("edge"));
    let optionized = config().downgrade::<ConfigRaw>();
    assert_eq!(optionized.addr.as_deref(), Some("127.0.0.1:80"));
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Plain {
    name: String,
    #[optionize(flatten)]
    retries: u8,
}

#[test]
fn an_infallible_object_loads_by_reference() {
    let mut subject = Plain {
        name: "a".into(),
        retries: 1,
    };
    let raw = PlainRaw {
        name: Some("b".into()),
        retries: 3,
    };
    subject.load(&raw);
    assert_eq!(
        subject,
        Plain {
            name: "b".into(),
            retries: 3
        }
    );
    // Patching has not consumed the raw patch, so it can be used on another subject.
    let mut other = Plain {
        name: "c".into(),
        retries: 0,
    };
    (&raw).patch(&mut other);
    assert_eq!(other, subject);
    subject.try_load(&raw).unwrap();
    assert_eq!(raw.name.as_deref(), Some("b"));
}

#[test]
fn the_same_raw_patch_applies_to_two_subjects() {
    let raw = raw("10.0.0.1:1", "9");
    let (mut first, mut second) = (config(), config());
    first.try_load(&raw).unwrap();
    (&raw).try_patch(&mut second).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.port, 9);
}

#[optionized]
#[optionize(name = "&{}Raw", default(|object| Defaulted {
    label: "unused".into(),
    host: "fallback".into(),
    port: object.retries.map_or(0, u16::from),
    retries: 0,
}))]
#[derive(Debug, PartialEq)]
struct Defaulted {
    #[optionize(default(|object| object.host_name()))]
    label: String,
    host: String,
    port: u16,
    retries: u8,
}

impl DefaultedRaw {
    fn host_name(&self) -> String {
        self.host.clone().unwrap_or_else(|| "none".into())
    }
}

#[test]
fn defaults_read_the_owned_object_in_borrowed_mode() {
    let raw = DefaultedRaw {
        label: None,
        host: Some("edge".into()),
        port: None,
        retries: Some(4),
    };
    let config = (&raw).upgrade().unwrap();
    // The default function of a field gets the raw object. The default of the struct fills the
    // other fields.
    assert_eq!(config.label, "edge");
    assert_eq!(config.port, 4);
    assert_eq!(config.host, "edge");

    let raw = DefaultedRaw {
        label: None,
        host: None,
        port: None,
        retries: None,
    };
    let config = (&raw).upgrade().unwrap();
    assert_eq!(config.label, "none");
    assert_eq!(config.host, "fallback");
    assert_eq!(config.retries, 0);
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Endpoint {
    host: String,
    #[optionize(as = String, with(try_from = parse_port, into = |port| port.to_string()))]
    port: u16,
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Cluster {
    label: String,
    #[optionize(nest = EndpointRaw)]
    primary: Endpoint,
    #[optionize(flatten, nest = EndpointRaw)]
    fallback: Endpoint,
}

fn endpoint(host: &str, port: &str) -> EndpointRaw {
    EndpointRaw {
        host: Some(host.into()),
        port: Some(port.into()),
    }
}

fn cluster() -> Cluster {
    Cluster {
        label: "a".into(),
        primary: Endpoint {
            host: "p".into(),
            port: 1,
        },
        fallback: Endpoint {
            host: "f".into(),
            port: 2,
        },
    }
}

#[test]
fn nested_children_upgrade_through_borrows() {
    let raw = ClusterRaw {
        label: Some("a".into()),
        primary: Some(endpoint("p", "1")),
        fallback: endpoint("f", "2"),
    };
    assert_eq!((&raw).upgrade().unwrap(), cluster());
    assert!(raw.primary.is_some());
}

#[test]
fn a_nested_conversion_failure_is_reported_as_nested() {
    let mut raw = ClusterRaw {
        label: Some("a".into()),
        primary: Some(endpoint("p", "one")),
        fallback: endpoint("f", "two"),
    };
    // No field is missing, so `validate` succeeds. The values cannot be converted, so `upgrade`
    // fails.
    assert!(Upgrade::<Cluster>::validate(&&raw).is_ok());
    let errors = (&raw).upgrade().unwrap_err();
    assert_eq!(errors.len(), 2);
    assert!(
        errors
            .iter()
            .all(|e| matches!(e.kind, ErrorKind::Nested(_)))
    );

    raw.primary = Some(endpoint("p", "1"));
    raw.fallback = endpoint("f", "2");
    assert_eq!((&raw).upgrade().unwrap(), cluster());
}

#[test]
fn nested_incompleteness_is_validated() {
    let raw = ClusterRaw {
        label: Some("a".into()),
        primary: Some(EndpointRaw {
            host: None,
            port: Some("1".into()),
        }),
        fallback: EndpointRaw {
            host: None,
            port: None,
        },
    };
    // There is one error for each missing field of a nested object.
    let errors = Upgrade::<Cluster>::validate(&&raw).unwrap_err();
    assert_eq!(errors.len(), 3);
}

#[test]
fn try_load_is_atomic_across_a_nested_borrow() {
    let mut subject = cluster();
    let mut raw = ClusterRaw {
        label: Some("b".into()),
        primary: Some(EndpointRaw {
            host: Some("q".into()),
            port: Some("11".into()),
        }),
        fallback: EndpointRaw {
            host: None,
            port: Some("bad".into()),
        },
    };
    let errors = subject.try_load(&raw).unwrap_err();
    assert!(
        errors
            .iter()
            .all(|e| matches!(e.kind, ErrorKind::Nested(_)))
    );
    assert_eq!(subject, cluster());

    raw.fallback.port = Some("22".into());
    subject.try_load(&raw).unwrap();
    assert_eq!(subject.label, "b");
    assert_eq!(
        subject.primary,
        Endpoint {
            host: "q".into(),
            port: 11
        }
    );
    assert_eq!(
        subject.fallback,
        Endpoint {
            host: "f".into(),
            port: 22
        }
    );
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Leaf {
    value: u8,
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Tree {
    #[optionize(nest = LeafRaw)]
    leaf: Leaf,
    #[optionize(flatten, nest = LeafRaw)]
    spare: Leaf,
}

#[test]
fn an_infallible_tree_patches_by_reference() {
    let mut tree = Tree {
        leaf: Leaf { value: 1 },
        spare: Leaf { value: 2 },
    };
    let raw = TreeRaw {
        leaf: Some(LeafRaw { value: Some(5) }),
        spare: LeafRaw { value: None },
    };
    tree.load(&raw);
    assert_eq!((tree.leaf.value, tree.spare.value), (5, 2));
    tree.leaf.value = 0;
    (&raw).patch(&mut tree);
    assert_eq!(tree.leaf.value, 5);
}

mod wire {
    #[derive(Debug, Default)]
    pub struct Config {
        pub name: Option<String>,
        pub tags: Option<Vec<String>>,
    }

    #[derive(Debug)]
    pub struct Patch<Value> {
        pub value: Option<Value>,
    }

    pub struct Child {
        pub name: Option<String>,
    }

    pub struct Parent {
        pub label: Option<String>,
        pub child: Option<Child>,
    }
}

#[optionized]
#[optionize(object = "&'o wire::Config")]
#[derive(Debug, PartialEq)]
struct Borrowing<'o> {
    #[optionize(as = String, with(from = String::as_str, into = |name| name.to_owned()))]
    name: &'o str,
    #[optionize(as = "Vec<String>", with(from = |tags: &Vec<String>| tags.as_slice(), into = |tags| tags.to_vec()))]
    tags: &'o [String],
}

#[test]
fn the_subject_borrows_from_the_object() {
    let raw = wire::Config {
        name: Some("node".into()),
        tags: Some(vec!["a".into(), "b".into()]),
    };
    let config = (&raw).upgrade().unwrap();
    assert_eq!(
        config,
        Borrowing {
            name: "node",
            tags: &["a".to_owned(), "b".to_owned()]
        }
    );
    // The raw value still exists, and the subject borrows from it.
    assert_eq!(raw.name.as_deref(), Some("node"));

    let mut config = Borrowing {
        name: "old",
        tags: &[],
    };
    config.load(&raw);
    assert_eq!(config.name, "node");
    config.try_load(&raw).unwrap();
    let owned = config.downgrade::<wire::Config>();
    assert_eq!(owned.name.as_deref(), Some("node"));
}

#[test]
fn an_incomplete_external_object_cannot_upgrade() {
    let raw = wire::Config::default();
    assert_eq!((&raw).upgrade().unwrap_err().len(), 2);
}

#[optionized]
#[optionize(name = "&'a {}Raw")]
#[derive(Debug, PartialEq)]
struct Named {
    value: u16,
}

#[test]
fn an_explicit_lifetime_names_the_borrow() {
    let raw = NamedRaw { value: Some(3) };
    assert_eq!((&raw).upgrade().unwrap(), Named { value: 3 });
    let mut named = Named { value: 0 };
    named.load(&raw);
    assert_eq!(named.value, 3);
}

#[optionized]
#[optionize(object = &wire::Patch::<Value>)]
#[derive(Debug, PartialEq)]
struct Direct<Value> {
    value: Value,
}

#[test]
fn an_unquoted_reference_selects_the_object() {
    let raw = wire::Patch {
        value: Some(String::from("x")),
    };
    assert_eq!(
        (&raw).upgrade().unwrap(),
        Direct {
            value: "x".to_owned()
        }
    );
    let mut direct = Direct {
        value: String::new(),
    };
    direct.load(&raw);
    assert_eq!(direct.value, "x");
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Generic<Value, const N: usize> {
    value: Value,
    items: [u8; N],
}

#[test]
fn generic_structs_borrow_too() {
    let raw = GenericRaw::<String, 2> {
        value: Some("v".into()),
        items: Some([1, 2]),
    };
    let generic = (&raw).upgrade().unwrap();
    assert_eq!(
        generic,
        Generic {
            value: "v".to_owned(),
            items: [1, 2]
        }
    );
    let mut other = Generic {
        value: String::new(),
        items: [0; 2],
    };
    other.load(&raw);
    assert_eq!(other, generic);
}

#[derive(Debug, PartialEq)]
struct Id(u32);

impl From<u32> for Id {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<Id> for u32 {
    fn from(value: Id) -> Self {
        value.0
    }
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Bare {
    #[optionize(as = i64, with(try_from, into = i64::from))]
    small: u8,
    #[optionize(as = u32)]
    wide: Id,
}

#[test]
fn conversions_without_functions_clone_the_raw_value() {
    let raw = BareRaw {
        small: Some(300),
        wide: Some(7),
    };
    let errors = (&raw).upgrade().unwrap_err();
    assert_eq!(converted(&errors), ["small"]);
    let raw = BareRaw {
        small: Some(30),
        wide: Some(7),
    };
    assert_eq!(
        (&raw).upgrade().unwrap(),
        Bare {
            small: 30,
            wide: Id(7)
        }
    );
    assert_eq!(raw.wide, Some(7));
}

// The macro would call the lifetime of the borrow `'o`, but the struct already has a parameter
// with this name, so the macro has to choose another one.
#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Window<'o> {
    values: &'o [u8],
}

#[test]
fn the_fresh_lifetime_avoids_the_structs_own() {
    let data = [1, 2, 3];
    let raw = WindowRaw {
        values: Some(&data),
    };
    assert_eq!((&raw).upgrade().unwrap(), Window { values: &data });
    let mut window = Window { values: &[] };
    window.load(&raw);
    assert_eq!(window.values, &data);
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq, Clone)]
struct Inner<Value: Clone> {
    value: Value,
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Outer<Value: Clone> {
    #[optionize(nest = "InnerRaw<Value>")]
    inner: Inner<Value>,
}

#[test]
fn a_generic_parent_borrows_a_generic_child() {
    let raw = OuterRaw {
        inner: Some(InnerRaw { value: Some(3u8) }),
    };
    let mut outer = (&raw).upgrade().unwrap();
    assert_eq!(outer.inner.value, 3);
    outer.load(&OuterRaw {
        inner: Some(InnerRaw { value: Some(4u8) }),
    });
    assert_eq!(outer.inner.value, 4);
}

#[optionized]
#[optionize(object = "&'o wire::Child")]
struct Child<'o> {
    #[optionize(as = String, with(from = String::as_str, into = |name| name.to_owned()))]
    name: &'o str,
}

#[optionized]
#[optionize(object = "&'o wire::Parent")]
struct Parent<'o> {
    #[optionize(as = String, with(from = String::as_str, into = |label| label.to_owned()))]
    label: &'o str,
    #[optionize(nest = "wire::Child")]
    child: Child<'o>,
}

#[test]
fn a_nested_subject_borrows_through_the_parents_lifetime() {
    let raw = wire::Parent {
        label: Some("parent".into()),
        child: Some(wire::Child {
            name: Some("child".into()),
        }),
    };
    let parent = (&raw).upgrade().unwrap();
    assert_eq!((parent.label, parent.child.name), ("parent", "child"));
}
